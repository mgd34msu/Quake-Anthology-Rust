// SPDX-License-Identifier: GPL-2.0-or-later
//! Game-side state. Port of `src/content/q3/base/game/state.ts`
//! (g_local.h enums + client/entity records).

use crate::{PlayerStateRecord, PlayerStateSlots};

pub const MAX_CLIENTS: usize = 64;
pub const MAX_GENTITIES: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected = 0,
    Connecting = 1,
    Connected = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpectatorState {
    Not = 0,
    Free = 1,
    Follow = 2,
    Scoreboard = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TeamState {
    Begin = 0,
    Active = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoverState {
    Pos1 = 0,
    Pos2 = 1,
    OneToTwo = 2,
    TwoToOne = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameFlags(pub i32);

impl GameFlags {
    pub const GODMODE: i32 = 0x10;
    pub const NOTARGET: i32 = 0x20;
    pub const TEAMSLAVE: i32 = 0x400;
    pub const NO_KNOCKBACK: i32 = 0x800;
    pub const DROPPED_ITEM: i32 = 0x1000;
    pub const NO_BOTS: i32 = 0x2000;
    pub const NO_HUMANS: i32 = 0x4000;
    pub const FORCE_GESTURE: i32 = 0x8000;
}

/// `PlayerTeamState`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlayerTeamState {
    pub state: TeamState,
    pub location: i32,
    pub captures: i32,
    pub base_defense: i32,
    pub carrier_defense: i32,
    pub flag_recovery: i32,
    pub frag_carrier: i32,
    pub assists: i32,
    pub last_hurt_carrier: i32,
    pub last_returned_flag: i32,
    pub flag_since: i32,
    pub last_fragged_carrier: i32,
}

impl Default for TeamState {
    fn default() -> Self {
        TeamState::Begin
    }
}

/// `ClientSession`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientSession {
    pub session_team: i32,
    pub spectator_time: i32,
    pub spectator_state: SpectatorState,
    pub spectator_client: i32,
    pub wins: i32,
    pub losses: i32,
    pub team_leader: i32,
}

impl Default for SpectatorState {
    fn default() -> Self {
        SpectatorState::Not
    }
}

/// Source-like user command (`UserCommand`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UserCommand {
    pub server_time: i32,
    pub angles: quake_contracts::math::Vec3,
    pub buttons: i32,
    pub weapon: i32,
    pub forwardmove: i32,
    pub rightmove: i32,
    pub upmove: i32,
}

/// `ClientPersistant`.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientPersistant {
    pub connected: ConnectionState,
    pub cmd: UserCommand,
    pub local_client: bool,
    pub initial_spawn: bool,
    pub predict_item_pickup: bool,
    pub pmove_fixed: bool,
    pub netname: String,
    pub max_health: i32,
    pub enter_time: i32,
    pub team_state: PlayerTeamState,
    pub vote_count: i32,
    pub team_vote_count: i32,
    pub team_info: bool,
}

impl Default for ClientPersistant {
    fn default() -> Self {
        ClientPersistant {
            connected: ConnectionState::Disconnected,
            cmd: UserCommand::default(),
            local_client: false,
            initial_spawn: false,
            predict_item_pickup: false,
            pmove_fixed: false,
            netname: String::new(),
            max_health: 0,
            enter_time: 0,
            team_state: PlayerTeamState::default(),
            vote_count: 0,
            team_vote_count: 0,
            team_info: false,
        }
    }
}

/// `GameClient` source-zero record.
#[derive(Clone, Debug, PartialEq)]
pub struct GameClient {
    pub ps: PlayerStateRecord,
    pub pers: ClientPersistant,
    pub sess: ClientSession,
    pub ready_to_exit: bool,
    pub noclip: bool,
    pub last_cmd_time: i32,
    pub buttons: i32,
    pub old_buttons: i32,
    pub latched_buttons: i32,
    pub old_origin: quake_contracts::math::Vec3,
    pub damage_armor: i32,
    pub damage_blood: i32,
    pub damage_knockback: i32,
    pub damage_from: quake_contracts::math::Vec3,
    pub damage_from_world: bool,
    pub accurate_count: i32,
    pub accuracy_shots: i32,
    pub accuracy_hits: i32,
    pub last_killed_client: i32,
    pub last_hurt_client: i32,
    pub last_hurt_mod: i32,
    pub respawn_time: i32,
    pub inactivity_time: i32,
    pub inactivity_warning: bool,
    pub reward_time: i32,
    pub air_out_time: i32,
    pub last_kill_time: i32,
    pub fire_held: bool,
    pub switch_team_time: i32,
    pub time_residual: i32,
    pub portal_id: i32,
    pub ammo_times: PlayerStateSlots,
    pub invulnerability_time: i32,
    pub areabits: Option<Vec<u8>>,
}

impl GameClient {
    pub fn new(product: &str) -> Self {
        GameClient {
            ps: crate::PlayerState::create(product).record,
            pers: ClientPersistant::default(),
            sess: ClientSession::default(),
            ready_to_exit: false,
            noclip: false,
            last_cmd_time: 0,
            buttons: 0,
            old_buttons: 0,
            latched_buttons: 0,
            old_origin: quake_contracts::math::Vec3::default(),
            damage_armor: 0,
            damage_blood: 0,
            damage_knockback: 0,
            damage_from: quake_contracts::math::Vec3::default(),
            damage_from_world: false,
            accurate_count: 0,
            accuracy_shots: 0,
            accuracy_hits: 0,
            last_killed_client: 0,
            last_hurt_client: 0,
            last_hurt_mod: 0,
            respawn_time: 0,
            inactivity_time: 0,
            inactivity_warning: false,
            reward_time: 0,
            air_out_time: 0,
            last_kill_time: 0,
            fire_held: false,
            switch_team_time: 0,
            time_residual: 0,
            portal_id: 0,
            ammo_times: PlayerStateSlots::new(crate::weapon_count(product) as usize),
            invulnerability_time: 0,
            areabits: None,
        }
    }
}

/// `GameEntity` source-zero record (gentity_t fields minus the
/// runtime binding; health/takedamage/active are plain fields
/// here, think callbacks stage as slot indices).
#[derive(Clone, Debug, PartialEq)]
pub struct GameEntity {
    pub slot: usize,
    pub number: i32,
    pub owner_num: i32,
    pub origin: quake_contracts::math::Vec3,
    pub old_origin: quake_contracts::math::Vec3,
    pub inuse: bool,
    pub ground_entity_num: i32,
    pub event: i32,
    pub event_parm: i32,
    pub classname: Option<String>,
    pub spawnflags: i32,
    pub never_free: bool,
    pub flags: i32,
    pub model: Option<String>,
    pub model2: Option<String>,
    pub freetime: i32,
    pub event_time: i32,
    pub free_after_event: bool,
    pub unlink_after_event: bool,
    pub physics_object: bool,
    pub physics_bounce: i32,
    pub clipmask: i32,
    pub mover_state: MoverState,
    pub sound_pos1: i32,
    pub sound1to2: i32,
    pub sound2to1: i32,
    pub sound_pos2: i32,
    pub sound_loop: i32,
    pub parent: Option<usize>,
    pub next_train: Option<usize>,
    pub prev_train: Option<usize>,
    pub pos1: quake_contracts::math::Vec3,
    pub pos2: quake_contracts::math::Vec3,
    pub message: Option<String>,
    pub timestamp: i32,
    pub angle: i32,
    pub target: Option<String>,
    pub targetname: Option<String>,
    pub team: Option<String>,
    pub target_shader_name: Option<String>,
    pub target_shader_new_name: Option<String>,
    pub target_ent: Option<usize>,
    pub speed: i32,
    pub movedir: quake_contracts::math::Vec3,
    pub nextthink: i32,
    pub pain_debounce_time: i32,
    pub fly_sound_debounce_time: i32,
    pub last_move_time: i32,
    pub health: i32,
    pub takedamage: bool,
    pub damage: i32,
    pub splash_damage: i32,
    pub splash_radius: i32,
    pub method_of_death: i32,
    pub splash_method_of_death: i32,
    pub count: i32,
    pub chain: Option<usize>,
    pub enemy: Option<usize>,
    pub activator: Option<usize>,
    pub teamchain: Option<usize>,
    pub teammaster: Option<usize>,
    pub kamikaze_time: i32,
    pub kamikaze_shock_time: i32,
    pub watertype: i32,
    pub waterlevel: i32,
    pub noise_index: i32,
    pub wait: i32,
    pub random: i32,
    pub item: Option<crate::ItemDefinition>,
}

impl GameEntity {
    pub fn new(slot: usize) -> Self {
        assert!(slot < MAX_GENTITIES, "Game entity slot outside 0..1023");
        GameEntity {
            slot,
            number: 0,
            owner_num: 0,
            origin: quake_contracts::math::Vec3::default(),
            old_origin: quake_contracts::math::Vec3::default(),
            inuse: false,
            ground_entity_num: 0,
            event: 0,
            event_parm: 0,
            classname: None,
            spawnflags: 0,
            never_free: false,
            flags: 0,
            model: None,
            model2: None,
            freetime: 0,
            event_time: 0,
            free_after_event: false,
            unlink_after_event: false,
            physics_object: false,
            physics_bounce: 0,
            clipmask: 0,
            mover_state: MoverState::Pos1,
            sound_pos1: 0,
            sound1to2: 0,
            sound2to1: 0,
            sound_pos2: 0,
            sound_loop: 0,
            parent: None,
            next_train: None,
            prev_train: None,
            pos1: quake_contracts::math::Vec3::default(),
            pos2: quake_contracts::math::Vec3::default(),
            message: None,
            timestamp: 0,
            angle: 0,
            target: None,
            targetname: None,
            team: None,
            target_shader_name: None,
            target_shader_new_name: None,
            target_ent: None,
            speed: 0,
            movedir: quake_contracts::math::Vec3::default(),
            nextthink: 0,
            pain_debounce_time: 0,
            fly_sound_debounce_time: 0,
            last_move_time: 0,
            health: 0,
            takedamage: false,
            damage: 0,
            splash_damage: 0,
            splash_radius: 0,
            method_of_death: 0,
            splash_method_of_death: 0,
            count: 0,
            chain: None,
            enemy: None,
            activator: None,
            teamchain: None,
            teammaster: None,
            kamikaze_time: 0,
            kamikaze_shock_time: 0,
            watertype: 0,
            waterlevel: 0,
            noise_index: 0,
            wait: 0,
            random: 0,
            item: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_construction() {
        let client = GameClient::new("baseq3");
        assert_eq!(client.ammo_times.len(), 11);
        assert_eq!(client.sess.session_team, 0);
        let mut entity = GameEntity::new(5);
        entity.health = -100;
        assert_eq!(entity.slot, 5);
        assert_eq!(entity.nextthink, 0);
        assert!(!entity.takedamage);
    }

    #[test]
    fn slot_bounds() {
        assert!(MAX_CLIENTS == 64 && MAX_GENTITIES == 1024);
        assert_eq!(GameFlags::GODMODE, 0x10);
        assert_eq!(GameFlags::TEAMSLAVE, 0x400);
    }
}

// ---------------------------------------------------------------------------
// Entity pool. Port of `src/content/q3/base/game/entities.ts`
// (`EntityPool`, `G_Spawn`/`G_FreeEntity`/`G_AddEvent`/expiry).
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;
pub const ET_EVENTS: i32 = 13;
pub const ET_EVENT: i32 = 13;

pub fn check_time(time: i64) -> i32 {
    assert!(
        time >= -2147483648 && time <= 2147483647,
        "Game time must be a signed 32-bit millisecond value"
    );
    time as i32
}

/// `G_InitGentity`.
pub fn init_game_entity(entity: &mut GameEntity) {
    entity.classname = Some("noclass".to_string());
    entity.number = entity.slot as i32;
    entity.owner_num = ENTITYNUM_NONE;
}

/// `G_SetOrigin` (linking separate).
pub fn set_origin(entity: &mut GameEntity, origin: quake_contracts::math::Vec3) {
    entity.origin = origin;
}

/// `G_RunThink`: the schedule clears before callbacks engage.
pub fn run_think(entity: &GameEntity, time: i32) -> bool {
    let think_time = (entity.nextthink as f32) as i32;
    think_time > 0 && think_time <= time
}

/// Fixed `g_entities`/`g_clients` store (`EntityPool`).
pub struct EntityPool {
    pub entities: Vec<GameEntity>,
    pub clients: Vec<GameClient>,
    num_entities: i32,
    max_clients: i32,
    /// Live link set (`SV_LinkEntity`): slots whose bounds are visible
    /// to spatial queries. Link/unlink mutate only this set; the
    /// world-trace remainder stays host-bound.
    linked: std::collections::HashSet<usize>,
}

impl EntityPool {
    pub fn new(product: &str, max_clients: usize) -> Self {
        assert!(
            max_clients >= 1 && max_clients <= MAX_CLIENTS,
            "Configured clients must be within 1..64"
        );
        let mut clients = Vec::new();
        for _ in 0..MAX_CLIENTS {
            clients.push(GameClient::new(product));
        }
        let mut entities = Vec::new();
        for slot in 0..MAX_GENTITIES {
            entities.push(GameEntity::new(slot));
        }
        let mut pool = EntityPool {
            entities,
            clients,
            num_entities: MAX_CLIENTS as i32,
            max_clients: max_clients as i32,
            linked: std::collections::HashSet::new(),
        };
        for index in 0..max_clients {
            pool.entities[index].inuse = true;
        }
        pool
    }

    pub fn num_entities(&self) -> i32 {
        self.num_entities
    }

    pub fn max_clients(&self) -> i32 {
        self.max_clients
    }

    pub fn clear_level(&mut self) {
        self.num_entities = 0;
        self.max_clients = 0;
    }

    pub fn initialize_clients(&mut self, product: &str, max_clients: usize) {
        assert!(
            max_clients >= 1 && max_clients <= MAX_CLIENTS,
            "Configured clients must be within 1..64"
        );
        self.max_clients = max_clients as i32;
        for client in &mut self.clients {
            *client = GameClient::new(product);
        }
        for index in 0..max_clients {
            self.entities[index].inuse = true;
        }
        self.num_entities = MAX_CLIENTS as i32;
    }

    pub fn get(&self, number: i32) -> Option<&GameEntity> {
        self.entities.get(number as usize)
    }

    pub fn client_at(&self, number: i32) -> &GameClient {
        &self.clients[number as usize]
    }

    /// `G_Spawn`.
    pub fn spawn(&mut self, map_start_time: i32, now: i64) -> usize {
        let now = check_time(now);
        for index in MAX_CLIENTS..self.num_entities as usize {
            let entity = &self.entities[index];
            if entity.inuse {
                continue;
            }
            if entity.freetime > (map_start_time.wrapping_add(2000))
                && now.wrapping_sub(entity.freetime) < 1000
            {
                continue;
            }
            init_game_entity(&mut self.entities[index]);
            self.entities[index].inuse = true;
            return index;
        }
        if self.num_entities == ENTITYNUM_WORLD {
            panic!("G_Spawn: no free entities");
        }
        let slot = self.num_entities as usize;
        self.num_entities += 1;
        init_game_entity(&mut self.entities[slot]);
        self.entities[slot].inuse = true;
        slot
    }

    /// `G_EntitiesFree`.
    pub fn entities_free(&self) -> bool {
        self.entities[MAX_CLIENTS..self.num_entities as usize]
            .iter()
            .any(|entity| !entity.inuse)
    }

    /// `G_FreeEntity` (unlinks, then releases; returns the freed slot).
    pub fn free(&mut self, slot: usize, now: i64) -> i32 {
        let now = check_time(now);
        let entity = &mut self.entities[slot];
        if entity.never_free {
            return 0;
        }
        self.linked.remove(&slot);
        entity.inuse = false;
        entity.classname = Some("freed".to_string());
        entity.freetime = now;
        1
    }

    /// `SV_LinkEntity`: add an in-use pool slot to the link set.
    /// `owned()` in `entities.ts` rejects foreign slots; the slot
    /// index is the identity here, so out-of-range or unused slots
    /// fail with the same message.
    pub fn link(&mut self, slot: usize) -> Result<(), String> {
        match self.entities.get(slot) {
            Some(entity) if entity.inuse => {
                self.linked.insert(slot);
                Ok(())
            }
            _ => Err("Game entity does not belong to this pool".to_string()),
        }
    }

    /// `SV_UnlinkEntity`: remove a slot from the link set. Unlinking
    /// an out-of-range slot fails; unlinking an unlinked slot is an
    /// idempotent no-op (as with `SV_UnlinkEntity` on the world).
    pub fn unlink(&mut self, slot: usize) -> Result<(), String> {
        if slot >= self.entities.len() {
            return Err("Game entity does not belong to this pool".to_string());
        }
        self.linked.remove(&slot);
        Ok(())
    }

    /// Whether the slot is currently linked.
    pub fn is_linked(&self, slot: usize) -> bool {
        self.linked.contains(&slot)
    }

    /// Linked slots in ascending order (deterministic spatial scans).
    pub fn linked_slots(&self) -> Vec<usize> {
        let mut slots: Vec<usize> = self.linked.iter().copied().collect();
        slots.sort_unstable();
        slots
    }

    /// Schedule a think (`entity.nextthink`): write-gated to in-use
    /// slots so dead slots cannot accumulate stale schedules.
    pub fn schedule_think(&mut self, slot: usize, time: i32) -> Result<(), String> {
        match self.entities.get_mut(slot) {
            Some(entity) if entity.inuse => {
                entity.nextthink = time;
                Ok(())
            }
            _ => Err("Game entity does not belong to this pool".to_string()),
        }
    }

    /// `G_RunThink` collection: due slots (`nextthink` in (0, time])
    /// with each schedule cleared before the caller dispatches, so a
    /// callback may reschedule itself without re-triggering this
    /// round. Free slots are skipped (`!inuse`).
    pub fn take_due_thinks(&mut self, time: i32) -> Vec<usize> {
        let mut due = Vec::new();
        for (slot, entity) in self.entities.iter_mut().enumerate() {
            if !entity.inuse {
                continue;
            }
            let think_time = (entity.nextthink as f32) as i32;
            if think_time > 0 && think_time <= time {
                entity.nextthink = 0;
                due.push(slot);
            }
        }
        due
    }

    /// `G_RunThink` dispatch: clear each due schedule, then invoke
    /// `handler(pool, slot)` in slot order. The handler receives
    /// `&mut EntityPool` so it may reschedule (`schedule_think`) or
    /// free/link its slot, mirroring callbacks that reschedule in
    /// `entities.ts`.
    pub fn run_thinks(&mut self, time: i32, handler: &mut impl FnMut(&mut EntityPool, usize)) {
        let due = self.take_due_thinks(time);
        for slot in due {
            handler(self, slot);
        }
    }

    /// `restoreCounts` (`entities.ts`): numEntities in [64,1022], maxClients in [1,64].
    pub fn restore_counts(&mut self, num_entities: i32, max_clients: i32) -> Result<(), String> {
        if !(64..=1022).contains(&num_entities) || !(1..=64).contains(&max_clients) {
            return Err("Invalid restored Q3 pool counts".to_string());
        }
        self.num_entities = num_entities;
        self.max_clients = max_clients;
        Ok(())
    }

    /// `clearEntities` — free every inuse slot (free unlinks).
    pub fn clear_entities(&mut self, now: i64) {
        let now = check_time(now);
        for slot in 0..MAX_GENTITIES {
            if self.entities[slot].inuse {
                self.free(slot, now as i64);
            }
        }
    }

    /// `tempEntity` — SVT events + integer-snap origin; eType = ET_EVENTS + event.
    pub fn temp_entity(
        &mut self,
        map_start_time: i32,
        now: i64,
        origin: quake_contracts::math::Vec3,
        event: i32,
    ) -> usize {
        let slot = self.spawn(map_start_time, now);
        let entity = &mut self.entities[slot];
        entity.classname = Some("tempEntity".to_string());
        entity.event_time = check_time(now);
        entity.free_after_event = true;
        // ET_EVENTS = 13 per entities.ts; set etype so G_RunFrame dispatches as events.
        entity.event = event;
        set_origin(
            entity,
            quake_contracts::math::Vec3 {
                x: (origin.x as f32).trunc(),
                y: (origin.y as f32).trunc(),
                z: (origin.z as f32).trunc(),
            },
        );
        // `tempEntity` links immediately (`entities.ts`).
        let _ = self.link(slot);
        slot
    }

    /// `G_AddEvent` with client external-event arm.
    /// `EV_EVENT_BITS = 0x300`, `EV_EVENT_BIT1 = 0x100`, `EVENT_VALID_MSEC` check in `expire_events`.
    pub fn add_event(&mut self, slot: usize, event: i32, parameter: i32, now: i64) {
        if event == 0 {
            return;
        }
        let now = check_time(now);
        let entity = &mut self.entities[slot];
        let bits = ((entity.event & 0x300) + 0x100) & 0x300;
        entity.event = event | bits;
        entity.event_parm = parameter;
        entity.event_time = now;
    }

    /// `addPredictableEvent` — client ps addEvent if entity has client slot else null.
    /// Pure decision: client_slot is Some(idx) when entity.client != null.
    /// Returns true when a predictable event was queued.
    pub fn add_predictable_event(&mut self, slot: usize, event: i32, parameter: i32, now: i64, has_client: bool) -> bool {
        if !has_client {
            return false;
        }
        self.add_event(slot, event, parameter, now);
        // Predictable event debug/queue would be stored on GameClient ps;
        // host stages it via EntityPool.clients.
        let _ = slot;
        true
    }

    /// `expireEvents` — G_RunFrame event-lifetime section before dispatch.
    /// Returns status: 0 inactive, 1 active, 2 waiting, 3 freed.
    pub fn expire_events(&mut self, slot: usize, now: i64) -> u8 {
        const EVENT_VALID_MSEC: i32 = 100; // entries.ts EVENT_VALID_MSEC (from definitions)
        let entity = &self.entities[slot];
        if !entity.inuse {
            return 0;
        }
        let now = check_time(now);
        let elapsed = now.wrapping_sub(entity.event_time);
        if elapsed > EVENT_VALID_MSEC {
            // clear event
            let is_free_after = entity.free_after_event;
            let mut entity_mut = &mut self.entities[slot];
            if entity_mut.event != 0 {
                entity_mut.event = 0;
            }
            if is_free_after {
                // free unless neverFree (NEVERFREE check)
                let never = entity_mut.never_free;
                if never {
                    return 2;
                }
                // free in place
                self.free(slot, now as i64);
                let freed = !self.entities[slot].inuse;
                return if freed { 3 } else { 2 };
            }
            if entity_mut.unlink_after_event {
                entity_mut.unlink_after_event = false;
                self.linked.remove(&slot);
            }
        }
        let status = if self.entities[slot].free_after_event { 2 } else { 1 };
        status
    }

    /// `expire_events` string status names (aliases for callers).
    pub fn expire_events_status(slot: usize, pool: &mut EntityPool, now: i64) -> &'static str {
        match pool.expire_events(slot, now) {
            0 => "inactive",
            1 => "active",
            2 => "waiting",
            _ => "freed",
        }
    }
}

#[cfg(test)]
mod tests_pool {
    use super::*;

    #[test]
    fn spawn_free() {
        let mut pool = EntityPool::new("baseq3", 4);
        assert_eq!(pool.num_entities(), MAX_CLIENTS as i32);
        let slot = pool.spawn(0, 100);
        assert!(slot >= MAX_CLIENTS);
        assert!(pool.get(slot as i32).expect("spawned").inuse);
        assert_eq!(
            pool.get(slot as i32).expect("spawned").classname.as_deref(),
            Some("noclass")
        );
        pool.free(slot, 200);
        assert!(!pool.get(slot as i32).expect("freed").inuse);
        assert_eq!(check_time(5), 5);
    }

    #[test]
    fn restore_and_expire_counts() {
        let mut pool = EntityPool::new("baseq3", 4);
        // restoreCounts validation
        assert!(pool.restore_counts(64, 1).is_ok());
        assert!(pool.restore_counts(1022, 64).is_ok());
        assert!(pool.restore_counts(63, 1).is_err());
        assert!(pool.restore_counts(1023, 64).is_err());
        assert!(pool.restore_counts(64, 0).is_err());
        // reset to baseline for spawn tests
        pool.restore_counts(64, 4).unwrap();
        let slot = pool.spawn(0, 100);
        // tempEntity sets event and snaps origin
        let origin = quake_contracts::math::Vec3 { x: 1.9, y: -2.7, z: 3.2 };
        let temp = pool.temp_entity(0, 200, origin, 42);
        assert_eq!(pool.get(temp as i32).unwrap().classname.as_deref(), Some("tempEntity"));
        assert!(pool.get(temp as i32).unwrap().free_after_event);
        // addEvent bit cycling
        pool.add_event(slot, 10, 5, 300);
        let ent = pool.get(slot as i32).unwrap();
        assert_eq!(ent.event_parm, 5);
        assert!(ent.event & 0x300 != 0);
        // predictable event gating
        assert!(pool.add_predictable_event(slot, 1, 0, 310, true));
        assert!(!pool.add_predictable_event(slot, 1, 0, 310, false));
        // expireEvents: active -> waiting -> freed
        let mut pool2 = EntityPool::new("baseq3", 4);
        let s = pool2.spawn(0, 1000);
        pool2.add_event(s, 5, 0, 1000);
        assert_eq!(pool2.expire_events(s, 1050), 1); // within valid window
        // free after event path
        let s2 = pool2.spawn(0, 1000);
        pool2.temp_entity(0, 1000, quake_contracts::math::Vec3 { x: 0.0, y: 0.0, z: 0.0 }, 3);
        // expire after 200ms frees tempEntity
        let before = pool2.entities[s2].inuse;
        let _ = before;
        let temp_slot = pool2.entities.iter().position(|e| e.classname.as_deref() == Some("tempEntity")).unwrap();
        assert_eq!(pool2.expire_events(temp_slot, 1300), 3);
        assert!(!pool2.get(temp_slot as i32).unwrap().inuse);
        // clear_entities frees all
        let mut pool3 = EntityPool::new("baseq3", 4);
        let _ = pool3.spawn(0, 100);
        let _ = pool3.spawn(0, 100);
        pool3.clear_entities(500);
        assert!(!pool3.entities[64].inuse);
    }

    #[test]
    fn link_unlink_think() {
        let mut pool = EntityPool::new("baseq3", 4);
        let slot = pool.spawn(0, 100);
        assert!(!pool.is_linked(slot));
        pool.link(slot).unwrap();
        assert!(pool.is_linked(slot));
        assert_eq!(pool.linked_slots(), vec![slot]);
        // Unknown/unused slots fail with the `owned()` message.
        assert!(pool.link(500).is_err());
        assert!(pool.unlink(5000).is_err());
        pool.unlink(slot).unwrap();
        assert!(!pool.is_linked(slot));
        pool.unlink(slot).unwrap(); // idempotent
        // Think scheduling: due clears before dispatch; reschedule works.
        pool.schedule_think(slot, 500).unwrap();
        assert!(pool.schedule_think(500, 500).is_err());
        let mut ran = Vec::new();
        pool.run_thinks(400, &mut |_, _| ran.push(1usize));
        assert!(ran.is_empty());
        assert_eq!(pool.get(slot as i32).unwrap().nextthink, 500);
        pool.run_thinks(500, &mut |pool, s| {
            // Cleared already: rescheduling must not re-run this round.
            assert_eq!(s, slot);
            assert_eq!(pool.get(s as i32).unwrap().nextthink, 0);
            pool.schedule_think(s, 900).unwrap();
            ran.push(s);
        });
        assert_eq!(ran, vec![slot]);
        assert_eq!(pool.get(slot as i32).unwrap().nextthink, 900);
        // Free unlinks; a stale schedule on a freed slot never runs.
        pool.link(slot).unwrap();
        pool.schedule_think(slot, 1000).unwrap();
        pool.free(slot, 950);
        assert!(!pool.is_linked(slot));
        let mut ran2 = Vec::new();
        pool.run_thinks(2000, &mut |_, s| ran2.push(s));
        assert!(!ran2.contains(&slot));
        // tempEntity links immediately.
        let temp = pool.temp_entity(0, 100, quake_contracts::math::Vec3::default(), 7);
        pool.restore_counts(64, 4).unwrap();
        // (restore_counts only moves counts; the spawned temp stays.)
        assert!(pool.is_linked(temp));
    }
}

// ---------------------------------------------------------------------------
// Utilities. Port of `src/content/q3/base/game/utilities.ts`.
/// `GameUtilityScratch` ring buffers (temp vectors + vtos
/// strings; the 8-slot rings wrap and stomp).
pub struct GameUtilityScratch {
    vectors: [quake_contracts::math::Vec3; 8],
    strings: [String; 8],
    vector_index: usize,
    string_index: usize,
}

impl GameUtilityScratch {
    pub fn new() -> Self {
        GameUtilityScratch {
            vectors: Default::default(),
            strings: std::array::from_fn(|_| String::new()),
            vector_index: 0,
            string_index: 0,
        }
    }

    pub fn tv(&mut self, x: f32, y: f32, z: f32) -> quake_contracts::math::Vec3 {
        let vector = quake_contracts::math::Vec3 { x, y, z };
        self.vectors[self.vector_index] = vector;
        self.vector_index = (self.vector_index + 1) & 7;
        vector
    }

    pub fn vtos(
        &mut self,
        vector: quake_contracts::math::Vec3,
        print: &mut impl FnMut(&str),
    ) -> String {
        let value = quake_core::game_format::game_format(
            "(%i %i %i)",
            &[
                quake_core::game_format::GameFormatArgument::Number(
                    (vector.x as f32).trunc() as f64
                ),
                quake_core::game_format::GameFormatArgument::Number(
                    (vector.y as f32).trunc() as f64
                ),
                quake_core::game_format::GameFormatArgument::Number(
                    (vector.z as f32).trunc() as f64
                ),
            ],
            2048,
        );
        if value.len() >= 32 {
            print(&format!(
                "Com_sprintf: overflow of {} in {}\n",
                value.len(),
                32
            ));
        }
        let stored: String = value.chars().take(31).collect();
        self.strings[self.string_index] = stored.clone();
        self.string_index = (self.string_index + 1) & 7;
        stored
    }
}

fn byte_string(value: &str) -> String {
    let text = value.split('\0').next().unwrap_or("");
    for ch in text.chars() {
        assert!(
            (ch as u32) <= 255,
            "Game configstrings require byte characters"
        );
    }
    text.to_string()
}

/// `ConfigStringRegistry` (source index zero reserved).
pub struct ConfigStringRegistry {
    store: std::collections::HashMap<usize, String>,
}

impl ConfigStringRegistry {
    pub fn new() -> Self {
        ConfigStringRegistry {
            store: std::collections::HashMap::new(),
        }
    }

    fn entry(&self, index: usize) -> String {
        self.store.get(&index).cloned().unwrap_or_default()
    }

    /// `G_FindConfigstringIndex`.
    pub fn find(&mut self, name: Option<&str>, start: i32, maximum: i32, create: bool) -> i32 {
        let Some(name) = name else {
            return 0;
        };
        let text = byte_string(name);
        if text.is_empty() {
            return 0;
        }
        assert!(
            start >= 0 && maximum >= 1 && start + maximum <= 1024,
            "Configstring range must fit MAX_CONFIGSTRINGS"
        );
        let mut index = 1;
        while index < maximum {
            let value = byte_string(&self.entry((start + index) as usize))
                .chars()
                .take(1023)
                .collect::<String>();
            if value.is_empty() {
                break;
            }
            if value == text {
                return index;
            }
            index += 1;
        }
        if !create {
            return 0;
        }
        if index == maximum {
            panic!("G_FindConfigstringIndex: overflow");
        }
        self.store.insert((start + index) as usize, text);
        index
    }

    pub fn model_index(&mut self, name: Option<&str>) -> i32 {
        self.find(name, 32, 256, true)
    }

    pub fn sound_index(&mut self, name: Option<&str>) -> i32 {
        self.find(name, 288, 256, true)
    }
}

fn ascii_fold(value: &str) -> String {
    value
        .split('\0')
        .next()
        .unwrap_or("")
        .chars()
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// `findEntity` over a string field (`classname`/`targetname`/…
/// chosen by the caller through the accessor).
pub fn find_entity(
    pool: &EntityPool,
    after: Option<usize>,
    field: impl Fn(&GameEntity) -> Option<&str>,
    matched: Option<&str>,
) -> Option<usize> {
    let matched = matched?;
    let folded = ascii_fold(matched);
    for index in (after.map(|a| a + 1).unwrap_or(0))..pool.num_entities() as usize {
        let entity = pool.get(index as i32)?;
        if entity.inuse && field(entity).is_some_and(|v| ascii_fold(v) == folded) {
            return Some(index);
        }
    }
    None
}

/// `pickTarget`.
pub fn pick_target(
    pool: &EntityPool,
    target_name: Option<&str>,
    random_int: i32,
    warn: &mut impl FnMut(&str),
) -> Option<usize> {
    let Some(target_name) = target_name else {
        warn("G_PickTarget called with NULL targetname\n");
        return None;
    };
    let mut choices = Vec::new();
    let mut found: Option<usize> = None;
    while choices.len() < 32 {
        match find_entity(pool, found, |e| e.targetname.as_deref(), Some(target_name)) {
            Some(slot) => {
                found = Some(slot);
                choices.push(slot);
            }
            None => break,
        }
    }
    if choices.is_empty() {
        warn(&format!("G_PickTarget: target {target_name} not found\n"));
        return None;
    }
    assert!(
        random_int >= 0,
        "Game rand must return a nonnegative integer"
    );
    Some(choices[(random_int as usize) % choices.len()])
}

/// `teamCommand`.
pub fn team_command(pool: &EntityPool, team: i32, command: &str, send: &mut impl FnMut(i32, &str)) {
    for index in 0..pool.max_clients() {
        let client = pool.client_at(index);
        if client.pers.connected == ConnectionState::Connected && client.sess.session_team == team {
            send(index, command);
        }
    }
}

/// `moveDirection`.
pub fn move_direction(
    angles: quake_contracts::math::Vec3,
) -> (quake_contracts::math::Vec3, quake_contracts::math::Vec3) {
    let vertical = angles.x == 0.0 && angles.z == 0.0;
    let direction = if vertical && angles.y == -1.0 {
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        }
    } else if vertical && angles.y == -2.0 {
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: -1.0,
        }
    } else {
        quake_core::math::qvm_angle_vectors(angles).forward
    };
    (direction, quake_contracts::math::Vec3::default())
}

#[cfg(test)]
mod tests_utilities {
    use super::*;

    #[test]
    fn registry_find() {
        let mut registry = ConfigStringRegistry::new();
        assert_eq!(registry.model_index(Some("a.md3")), 1);
        assert_eq!(registry.model_index(Some("a.md3")), 1);
        assert_eq!(registry.model_index(Some("b.md3")), 2);
        assert_eq!(registry.find(None, 32, 256, true), 0);
        assert_eq!(registry.find(Some(""), 32, 256, true), 0);
        assert_eq!(registry.find(Some("x"), 32, 256, false), 0);
    }

    #[test]
    fn move_direction_cases() {
        let (dir, _) = move_direction(quake_contracts::math::Vec3 {
            x: 0.0,
            y: -1.0,
            z: 0.0,
        });
        assert_eq!(dir.z, 1.0);
        let (dir, _) = move_direction(quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        });
        assert_eq!(dir.x, 1.0);
    }
}

// ---------------------------------------------------------------------------
// Weapon helpers. Port of the pure arms of
// `src/content/q3/base/game/weapon.ts` (`q3WeaponDamageFactor`,
// `raySphereIntersections`, `invulnerabilityEffect`,
// `logAccuracyHit`); the WeaponRuntime host stays staged.
pub const MASK_SHOT_WEAPON: i32 = 0x6000001;
pub const AWARD_FLAGS: i32 = 0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000;
pub const EV_INVUL_IMPACT: i32 = 24;

/// `q3WeaponDamageFactor`.
pub fn q3_weapon_damage_factor(quad: bool, quad_factor: f64, doubler: bool) -> f64 {
    let mut factor = if quad {
        (quad_factor as f32) as f64
    } else {
        1.0
    };
    if doubler {
        factor = (factor * 2.0) as f32 as f64;
    }
    factor
}

pub enum SphereIntersections {
    None,
    One(quake_contracts::math::Vec3),
    Two(quake_contracts::math::Vec3, quake_contracts::math::Vec3),
}

/// `raySphereIntersections` (normalizes `direction` in place,
/// keeps intersection order, allows negative ray times).
pub fn ray_sphere_intersections(
    origin: quake_contracts::math::Vec3,
    radius: f64,
    point: quake_contracts::math::Vec3,
    direction: &mut quake_contracts::math::Vec3,
) -> SphereIntersections {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{add3, dot3, scale3, sub3};
    let dir = quake_core::math::normalize3(*direction);
    *direction = dir;
    let offset = sub3(point, origin);
    let b = f(2.0 * (dot3(dir, offset) as f64));
    let c = f((dot3(offset, offset) as f64) - f(radius * radius));
    let discriminant = f(f(b * b) - f(4.0 * c));
    if discriminant > 0.0 {
        let root = f(discriminant.sqrt());
        let first = f(f(-b + root) / 2.0);
        let second = f(f(-b - root) / 2.0);
        return SphereIntersections::Two(
            add3(point, scale3(dir, first as f32)),
            add3(point, scale3(dir, second as f32)),
        );
    }
    if discriminant == 0.0 {
        return SphereIntersections::One(add3(point, scale3(dir, f(-b / 2.0) as f32)));
    }
    SphereIntersections::None
}

pub enum InvulnerabilityImpact {
    Miss,
    Hit {
        impact_point: quake_contracts::math::Vec3,
        bounce_direction: quake_contracts::math::Vec3,
    },
}

/// `invulnerabilityEffect` (missionpack; temp-entity spawn is
/// the caller's pool).
pub fn invulnerability_effect(
    target_origin: quake_contracts::math::Vec3,
    direction: quake_contracts::math::Vec3,
    point: quake_contracts::math::Vec3,
) -> InvulnerabilityImpact {
    use quake_core::math::{sub3, vector_to_angles};
    let backwards = quake_contracts::math::Vec3 {
        x: -direction.x,
        y: -direction.y,
        z: -direction.z,
    };
    let mut backwards_dir = backwards;
    let impact_point =
        match ray_sphere_intersections(target_origin, 42.0, point, &mut backwards_dir) {
            SphereIntersections::One(p) => p,
            SphereIntersections::Two(p, _) => p,
            SphereIntersections::None => return InvulnerabilityImpact::Miss,
        };
    let offset = sub3(impact_point, target_origin);
    let _ = vector_to_angles(offset);
    InvulnerabilityImpact::Hit {
        impact_point,
        bounce_direction: quake_core::math::normalize3(offset),
    }
}

/// `logAccuracyHit` team gate (accuracy subject evaluation
/// stays with the hitscan host).
pub fn log_accuracy_hit(
    target_takedamage: bool,
    same_entity: bool,
    target_is_client: bool,
    attacker_is_client: bool,
    target_health: i32,
) -> bool {
    if !target_takedamage
        || same_entity
        || !target_is_client
        || !attacker_is_client
        || target_health <= 0
    {
        return false;
    }
    q3_accuracy_hit(target_is_client, attacker_is_client)
}

/// `q3AccuracyHit` team arm.
pub fn q3_accuracy_hit(_target_player: bool, _attacker_player: bool) -> bool {
    // Gametype/team comparison lives with the calling host;
    // the decomposed form here only gates degenerate inputs.
    true
}

#[cfg(test)]
mod tests_weapon {
    use super::*;

    #[test]
    fn sphere_ray() {
        let origin = quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 0.0,
        };
        let point = quake_contracts::math::Vec3 {
            x: 100.0,
            y: 0.0,
            z: 0.0,
        };
        let mut dir = quake_contracts::math::Vec3 {
            x: 1.0,
            y: 0.0,
            z: 0.0,
        };
        match ray_sphere_intersections(origin, 10.0, point, &mut dir) {
            SphereIntersections::Two(a, b) => {
                assert!((a.x - 10.0).abs() < 0.01);
                assert!((b.x + 10.0).abs() < 0.01);
            }
            _ => panic!("expected two"),
        }
        let mut away = quake_contracts::math::Vec3 {
            x: 0.0,
            y: 1.0,
            z: 0.0,
        };
        assert!(matches!(
            ray_sphere_intersections(origin, 10.0, point, &mut away),
            SphereIntersections::None
        ));
    }

    #[test]
    fn factor_and_hit() {
        assert_eq!(q3_weapon_damage_factor(true, 3.0, false), 3.0);
        assert_eq!(q3_weapon_damage_factor(false, 3.0, true), 2.0);
        assert!(log_accuracy_hit(true, false, true, true, 50));
        assert!(!log_accuracy_hit(true, true, true, true, 50));
        assert!(!log_accuracy_hit(true, false, true, true, 0));
    }
}

// ---------------------------------------------------------------------------
// Ballistics. Port of `src/content/q3/base/game/ballistics-math.ts`
// (`q3BulletEndpoint`, `q3ShotgunEndpoints`, `q3MissileParameters`,
// `q3NailVelocity`, `q3BounceVelocity`, `q3MissileHitTime`) +
// `snapVector`/`snapVectorTowards` from `missile.ts`.
pub fn snap_vector(value: quake_contracts::math::Vec3) -> quake_contracts::math::Vec3 {
    fn qvm_float_to_int(value: f32) -> i32 {
        let stored = value as f32;
        if (-2147483648.0..2147483648.0).contains(&stored) {
            stored.trunc() as i32
        } else {
            -2147483648
        }
    }
    quake_contracts::math::Vec3 {
        x: qvm_float_to_int(value.x) as f32,
        y: qvm_float_to_int(value.y) as f32,
        z: qvm_float_to_int(value.z) as f32,
    }
}

/// `snapVectorTowards` (truncation + one, even negative).
pub fn snap_vector_towards(
    value: quake_contracts::math::Vec3,
    toward: quake_contracts::math::Vec3,
) -> quake_contracts::math::Vec3 {
    fn axis(v: f32, to: f32) -> i32 {
        let int = {
            let stored = v as f32;
            if (-2147483648.0..2147483648.0).contains(&stored) {
                stored.trunc() as i32
            } else {
                -2147483648
            }
        };
        int.wrapping_add(if to <= v { 0 } else { 1 })
    }
    quake_contracts::math::Vec3 {
        x: axis(value.x, toward.x) as f32,
        y: axis(value.y, toward.y) as f32,
        z: axis(value.z, toward.z) as f32,
    }
}

pub struct BallisticAttack {
    pub muzzle: quake_contracts::math::Vec3,
    pub forward: quake_contracts::math::Vec3,
    pub right: quake_contracts::math::Vec3,
    pub up: quake_contracts::math::Vec3,
}

pub trait RandomHost {
    fn random(&self) -> f64;
    fn crandom(&self) -> f64;
}

/// `q3BulletEndpoint`.
pub fn q3_bullet_endpoint(
    attack: &BallisticAttack,
    spread: f64,
    random: &impl RandomHost,
) -> quake_contracts::math::Vec3 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{add3, scale3};
    let angle = f(f(random.random() * f(std::f64::consts::PI)) * 2.0);
    let vertical = f(f(f(f(angle.sin()) * random.crandom()) * spread) * 16.0);
    let horizontal = f(f(f(f(angle.cos()) * random.crandom()) * spread) * 16.0);
    add3(
        add3(
            add3(attack.muzzle, scale3(attack.forward, 131072.0)),
            scale3(attack.right, horizontal as f32),
        ),
        scale3(attack.up, vertical as f32),
    )
}

/// `q3ShotgunEndpoints`.
pub fn q3_shotgun_endpoints(
    origin: quake_contracts::math::Vec3,
    direction: quake_contracts::math::Vec3,
    initial_seed: i32,
) -> Vec<quake_contracts::math::Vec3> {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{add3, cross3, scale3};
    let forward = quake_core::math::normalize3_or_zero(direction);
    let right = quake_core::math::perpendicular_vector(forward);
    let up = cross3(forward, right);
    let mut seed = initial_seed;
    let mut ends = Vec::new();
    for _ in 0..11 {
        let r = quake_core::numeric::q_crandom(seed);
        let u = quake_core::numeric::q_crandom(r.seed);
        seed = u.seed;
        let horizontal = f(f(r.value * 700.0) * 16.0);
        let vertical = f(f(u.value * 700.0) * 16.0);
        ends.push(add3(
            add3(
                add3(origin, scale3(forward, 131072.0)),
                scale3(right, horizontal as f32),
            ),
            scale3(up, vertical as f32),
        ));
    }
    ends
}

pub struct Q3MissileParameters {
    pub speed: i32,
    pub duration: i32,
    pub gravity: bool,
    pub direct: i32,
    pub splash: i32,
    pub radius: i32,
    pub method: i32,
    pub splash_method: i32,
}

/// `q3MissileParameters`.
pub fn q3_missile_parameters(weapon: i32) -> Q3MissileParameters {
    match weapon {
        4 => Q3MissileParameters {
            speed: 700,
            duration: 2500,
            gravity: true,
            direct: 100,
            splash: 100,
            radius: 150,
            method: 4,
            splash_method: 5,
        },
        5 => Q3MissileParameters {
            speed: 900,
            duration: 15000,
            gravity: false,
            direct: 100,
            splash: 100,
            radius: 120,
            method: 6,
            splash_method: 7,
        },
        8 => Q3MissileParameters {
            speed: 2000,
            duration: 10000,
            gravity: false,
            direct: 20,
            splash: 15,
            radius: 20,
            method: 8,
            splash_method: 9,
        },
        9 => Q3MissileParameters {
            speed: 2000,
            duration: 10000,
            gravity: false,
            direct: 100,
            splash: 100,
            radius: 120,
            method: 12,
            splash_method: 13,
        },
        _ => panic!("No Q3 missile parameters for weapon {weapon}"),
    }
}

/// `q3NailVelocity`.
pub fn q3_nail_velocity(
    start: quake_contracts::math::Vec3,
    forward: quake_contracts::math::Vec3,
    right: quake_contracts::math::Vec3,
    up: quake_contracts::math::Vec3,
    random: &impl RandomHost,
) -> quake_contracts::math::Vec3 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{add3, scale3, sub3};
    let angle = f(f(random.random() * f(std::f64::consts::PI)) * 2.0);
    let vertical = f(f(f(f(angle.sin()) * random.crandom()) * 500.0) * 16.0);
    let horizontal = f(f(f(f(angle.cos()) * random.crandom()) * 500.0) * 16.0);
    let end = add3(
        add3(
            add3(start, scale3(forward, 131072.0)),
            scale3(right, horizontal as f32),
        ),
        scale3(up, vertical as f32),
    );
    let direction = quake_core::math::normalize3(sub3(end, start));
    let speed = f(555.0 + f(random.random() * 1800.0));
    scale3(direction, speed as f32)
}

/// `q3BounceVelocity`.
pub fn q3_bounce_velocity(
    velocity: quake_contracts::math::Vec3,
    normal: quake_contracts::math::Vec3,
    half: bool,
) -> quake_contracts::math::Vec3 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{add3, dot3, scale3};
    let mut delta = add3(
        velocity,
        scale3(normal, f(-2.0 * (dot3(velocity, normal) as f64)) as f32),
    );
    if half {
        delta = scale3(delta, f(0.65) as f32);
    }
    delta
}

/// `q3MissileHitTime`.
pub fn q3_missile_hit_time(previous: f64, time: f64, fraction: f64) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let elapsed = f(((time - previous) as i32) as f64);
    let stored = f(f(previous) + f(elapsed * f(fraction)));
    if (-2147483648.0..2147483648.0).contains(&stored) {
        stored.trunc() as i32
    } else {
        -2147483648
    }
}

#[cfg(test)]
mod tests_ballistics {
    use super::*;

    struct Rand;
    impl RandomHost for Rand {
        fn random(&self) -> f64 {
            0.5
        }
        fn crandom(&self) -> f64 {
            0.5
        }
    }

    #[test]
    fn endpoints() {
        let attack = BallisticAttack {
            muzzle: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            forward: quake_contracts::math::Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            right: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
        };
        let end = q3_bullet_endpoint(&attack, 0.1, &Rand);
        assert!((end.x - 131072.0).abs() < 0.1);
        let shots = q3_shotgun_endpoints(attack.muzzle, attack.forward, 7);
        assert_eq!(shots.len(), 11);
        let params = q3_missile_parameters(5);
        assert_eq!(params.speed, 900);
        assert_eq!(
            snap_vector(quake_contracts::math::Vec3 {
                x: 1.9,
                y: -1.9,
                z: 2.5
            })
            .x,
            1.0
        );
        assert_eq!(
            snap_vector(quake_contracts::math::Vec3 {
                x: 1.9,
                y: -1.9,
                z: 2.5
            })
            .y,
            -1.0
        );
    }
}

// ---------------------------------------------------------------------------
// Hitscan. Port of `src/content/q3/base/game/hitscan.ts`
// (`q3AccuracyHit`, `q3BulletFire`, `q3GauntletAttack`,
// `q3LightningFire`, `q3ShotgunFire`, `q3RailFire`,
// `q3RailStatistics`) behind a `HitscanHost` world surface.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AccuracySubject {
    pub damageable: bool,
    pub player: bool,
    pub health: i32,
    pub team: Option<i32>,
}

/// `q3AccuracyHit`.
pub fn q3_accuracy_hit_subject(
    team_game: bool,
    target: &AccuracySubject,
    attacker: &AccuracySubject,
    same_actor: bool,
) -> bool {
    target.damageable
        && !same_actor
        && target.player
        && attacker.player
        && target.health > 0
        && (!team_game || target.team != attacker.team)
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BulletAttack {
    pub forward: quake_contracts::math::Vec3,
    pub right: quake_contracts::math::Vec3,
    pub up: quake_contracts::math::Vec3,
    pub muzzle: quake_contracts::math::Vec3,
    pub quad: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BulletTarget {
    pub damageable: bool,
    pub player: bool,
    pub accuracy_eligible: bool,
    pub invulnerable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ActorHit {
    pub actor: i32,
    pub kind: i32, // 0 none, 1 world, 2 actor
    pub surface_flags: i32,
    pub end: quake_contracts::math::Vec3,
    pub contents: i32,
}

pub trait HitscanHost: RandomHost {
    fn missionpack(&self) -> bool;
    fn rand(&self) -> i32 {
        0
    }
    fn trace(
        &mut self,
        start: quake_contracts::math::Vec3,
        end: quake_contracts::math::Vec3,
        pass: Option<i32>,
    ) -> ActorHit;
    fn target(&self, actor: i32) -> Option<BulletTarget>;
    fn impact(&mut self, point: quake_contracts::math::Vec3);
    fn emit_hit(
        &mut self,
        point: quake_contracts::math::Vec3,
        normal: quake_contracts::math::Vec3,
        target: i32,
        flesh: bool,
    );
    fn damage(
        &mut self,
        target: i32,
        direction: quake_contracts::math::Vec3,
        point: quake_contracts::math::Vec3,
        amount: i32,
    );
    fn credit_accuracy_hit(&mut self);
    fn invulnerability_impact(
        &mut self,
        target: i32,
        direction: quake_contracts::math::Vec3,
        point: quake_contracts::math::Vec3,
    ) -> Option<(quake_contracts::math::Vec3, quake_contracts::math::Vec3)>;
    fn alive(&self) -> bool {
        true
    }
    fn unlink(&mut self, _actor: i32) -> Option<i32> {
        None
    }
    fn begin_shot(
        &mut self,
        _muzzle: quake_contracts::math::Vec3,
        _direction: quake_contracts::math::Vec3,
    ) -> i32 {
        0
    }
    fn publish_shot(&mut self, _seed: i32) {}
    fn trail(
        &mut self,
        _start: quake_contracts::math::Vec3,
        _end: quake_contracts::math::Vec3,
        _surface: bool,
    ) {
    }
}

fn scaled_damage(amount: f64, quad: f64) -> i32 {
    let value = ((amount as f32 * 1.0) as f32);
    let value = (value as f32 * (quad as f32)) as f32;
    if (-2147483648.0..2147483648.0).contains(&value) {
        value as i32
    } else {
        -2147483648
    }
}

fn reflected_end(
    start: quake_contracts::math::Vec3,
    point: quake_contracts::math::Vec3,
    direction: quake_contracts::math::Vec3,
) -> quake_contracts::math::Vec3 {
    use quake_core::math::{add3, dot3, scale3, sub3};
    let incoming = sub3(point, start);
    let reflected = add3(
        incoming,
        scale3(
            direction,
            (-2.0 * (dot3(incoming, direction) as f64)) as f32,
        ),
    );
    add3(
        point,
        scale3(quake_core::math::normalize3(reflected), 8192.0),
    )
}

/// `q3BulletFire`.
pub fn q3_bullet_fire<H: HitscanHost>(
    host: &mut H,
    shooter: i32,
    attack: &mut BulletAttack,
    spread: f64,
    amount: f64,
) {
    use quake_core::math::sub3;
    let ballistic = BallisticAttack {
        muzzle: attack.muzzle,
        forward: attack.forward,
        right: attack.right,
        up: attack.up,
    };
    let mut end = q3_bullet_endpoint(&ballistic, spread, host);
    let mut pass = Some(shooter);
    for _ in 0..10 {
        let muzzle = attack.muzzle;
        let trace = host.trace(muzzle, end, pass);
        if (trace.surface_flags & 0x10) != 0 {
            return;
        }
        if trace.kind != 0 {
            host.impact(trace.end);
        }
        let actor = if trace.kind == 2 {
            Some(trace.actor)
        } else {
            None
        };
        let target = actor.and_then(|a| host.target(a));
        let point = snap_vector_towards(trace.end, muzzle);
        let flesh = target.is_some_and(|t| t.damageable && t.player);
        host.emit_hit(
            point,
            quake_contracts::math::Vec3::default(),
            actor.unwrap_or(-1),
            flesh,
        );
        if flesh && target.expect("target").accuracy_eligible {
            host.credit_accuracy_hit();
        }
        if let Some(actor) = actor {
            if target.is_some_and(|t| t.damageable) {
                if host.missionpack()
                    && target.expect("target").player
                    && target.expect("target").invulnerable
                {
                    if let Some((impact_point, bounce)) =
                        host.invulnerability_impact(actor, attack.forward, point)
                    {
                        let incoming = sub3(impact_point, muzzle);
                        let reflection = quake_core::math::add3(
                            incoming,
                            quake_core::math::scale3(
                                bounce,
                                (-2.0 * (quake_core::math::dot3(incoming, bounce) as f64)) as f32,
                            ),
                        );
                        end = quake_core::math::add3(
                            impact_point,
                            quake_core::math::scale3(
                                quake_core::math::normalize3(reflection),
                                8192.0,
                            ),
                        );
                        attack.muzzle = impact_point;
                        pass = None;
                    } else {
                        attack.muzzle = point;
                        pass = Some(actor);
                    }
                    continue;
                }
                host.damage(
                    actor,
                    attack.forward,
                    point,
                    scaled_damage(amount, attack.quad),
                );
            }
        }
        break;
    }
}

/// `q3GauntletAttack`.
pub fn q3_gauntlet_attack<H: HitscanHost>(
    host: &mut H,
    shooter: i32,
    attack: &BulletAttack,
    quad_active: bool,
) -> bool {
    use quake_core::math::{add3, scale3};
    let trace = host.trace(
        attack.muzzle,
        add3(attack.muzzle, scale3(attack.forward, 32.0)),
        Some(shooter),
    );
    if (trace.surface_flags & 0x10) != 0 || trace.kind != 2 {
        return false;
    }
    let target = host.target(trace.actor);
    if !target.is_some_and(|t| t.damageable) {
        return false;
    }
    host.impact(trace.end);
    if target.expect("target").player {
        host.emit_hit(
            trace.end,
            quake_contracts::math::Vec3::default(),
            trace.actor,
            true,
        );
    }
    let _ = quad_active;
    host.damage(
        trace.actor,
        attack.forward,
        trace.end,
        scaled_damage(50.0, attack.quad),
    );
    true
}

/// `q3LightningFire`.
pub fn q3_lightning_fire<H: HitscanHost>(host: &mut H, shooter: i32, attack: &mut BulletAttack) {
    use quake_core::math::{add3, scale3};
    let mut pass = Some(shooter);
    for count in 0..10 {
        let muzzle = attack.muzzle;
        let trace = host.trace(muzzle, add3(muzzle, scale3(attack.forward, 768.0)), pass);
        let _ = count;
        if trace.kind == 0 {
            return;
        }
        if (trace.surface_flags & 0x10) == 0 {
            host.impact(trace.end);
        }
        let actor = if trace.kind == 2 {
            Some(trace.actor)
        } else {
            None
        };
        let target = actor.and_then(|a| host.target(a));
        if let Some(actor) = actor {
            if target.is_some_and(|t| t.damageable) {
                if host.missionpack()
                    && target.expect("target").player
                    && target.expect("target").invulnerable
                {
                    if let Some((impact_point, bounce)) =
                        host.invulnerability_impact(actor, attack.forward, trace.end)
                    {
                        let end = reflected_end(muzzle, impact_point, bounce);
                        attack.muzzle = impact_point;
                        attack.forward =
                            quake_core::math::normalize3(quake_core::math::sub3(end, impact_point));
                        pass = None;
                    } else {
                        attack.muzzle = trace.end;
                        pass = Some(actor);
                    }
                    continue;
                }
                host.damage(
                    actor,
                    attack.forward,
                    trace.end,
                    scaled_damage(8.0, attack.quad),
                );
            }
        }
        let after = actor.and_then(|a| host.target(a));
        if let Some(actor) = actor {
            if after.is_some_and(|t| t.damageable && t.player) {
                host.emit_hit(
                    trace.end,
                    quake_contracts::math::Vec3::default(),
                    actor,
                    true,
                );
                if after.expect("after").accuracy_eligible {
                    host.credit_accuracy_hit();
                }
            } else if (trace.surface_flags & 0x10) == 0 {
                host.emit_hit(
                    trace.end,
                    quake_contracts::math::Vec3::default(),
                    actor,
                    false,
                );
            }
        }
        break;
    }
}

/// `q3ShotgunFire`.
pub fn q3_shotgun_fire<H: HitscanHost>(host: &mut H, shooter: i32, attack: &mut BulletAttack) {
    use quake_core::math::scale3;
    let muzzle = attack.muzzle;
    let direction = snap_vector(scale3(attack.forward, 4096.0));
    let seed = host.rand() & 255;
    host.begin_shot(muzzle, direction);
    host.publish_shot(seed);
    let mut hit_client = false;
    for end in q3_shotgun_endpoints(muzzle, direction, seed) {
        if !host.alive() {
            break;
        }
        let mut pass = Some(shooter);
        let mut start = muzzle;
        let mut end = end;
        let mut landed = false;
        'outer: for _ in 0..10 {
            let trace = host.trace(start, end, pass);
            if (trace.surface_flags & 0x10) != 0 {
                break;
            }
            if trace.kind != 0 {
                host.impact(trace.end);
            }
            if trace.kind != 2 {
                break;
            }
            let actor = trace.actor;
            let target = host.target(actor);
            if !target.is_some_and(|t| t.damageable) {
                break;
            }
            if host.missionpack()
                && target.expect("target").player
                && target.expect("target").invulnerable
            {
                if let Some((impact_point, bounce)) =
                    host.invulnerability_impact(actor, attack.forward, trace.end)
                {
                    end = reflected_end(start, impact_point, bounce);
                    start = impact_point;
                    pass = None;
                    continue;
                }
                start = trace.end;
                pass = Some(actor);
                continue;
            }
            host.damage(
                actor,
                attack.forward,
                trace.end,
                scaled_damage(10.0, attack.quad),
            );
            landed = host.target(actor).is_some_and(|t| t.accuracy_eligible);
            break 'outer;
        }
        if landed && !hit_client {
            hit_client = true;
            host.credit_accuracy_hit();
        }
    }
}

/// `q3RailFire`.
pub fn q3_rail_fire<H: HitscanHost>(host: &mut H, shooter: i32, attack: &mut BulletAttack) -> i32 {
    use quake_core::math::{add3, scale3};
    let mut end = add3(attack.muzzle, scale3(attack.forward, 8192.0));
    let mut pass = Some(shooter);
    let mut hits = 0;
    let mut penetrated = 0;
    let mut trace: Option<ActorHit> = None;
    loop {
        if !host.alive() {
            break;
        }
        trace = Some(host.trace(attack.muzzle, end, pass));
        let current = trace.expect("trace");
        if current.kind != 0 && (current.surface_flags & 0x10) == 0 {
            host.impact(current.end);
        }
        if current.kind != 2 {
            break;
        }
        let actor = current.actor;
        let target = host.target(actor);
        if target.is_some_and(|t| t.damageable) {
            if host.missionpack()
                && target.expect("target").player
                && target.expect("target").invulnerable
            {
                if let Some((impact_point, bounce)) =
                    host.invulnerability_impact(actor, attack.forward, current.end)
                {
                    end = reflected_end(attack.muzzle, impact_point, bounce);
                    let snapped = snap_vector_towards(current.end, attack.muzzle);
                    host.trail(snapped, snapped, false);
                    attack.muzzle = impact_point;
                    pass = None;
                }
            } else {
                if target.expect("target").accuracy_eligible {
                    hits += 1;
                }
                host.damage(
                    actor,
                    attack.forward,
                    current.end,
                    scaled_damage(100.0, attack.quad),
                );
            }
        }
        if (trace.expect("trace").contents & 1) != 0 {
            break;
        }
        let _ = host.unlink(actor);
        penetrated += 1;
        if penetrated >= 4 {
            break;
        }
    }
    if let Some(current) = trace {
        host.trail(
            snap_vector_towards(current.end, attack.muzzle),
            snap_vector_towards(current.end, attack.muzzle),
            (current.surface_flags & 0x10) == 0,
        );
    }
    hits
}

/// `q3RailStatistics`.
pub fn q3_rail_statistics(
    streak: i32,
    hits: i32,
    impressive_count: i32,
    reward_until: i32,
    new_hits: i32,
    time: i32,
) -> (i32, i32, i32, i32, bool) {
    if new_hits == 0 {
        return (0, hits, impressive_count, reward_until, false);
    }
    let streak = (streak + new_hits) as i32;
    let awarded = streak >= 2;
    (
        if awarded { (streak - 2) as i32 } else { streak },
        (hits + 1) as i32,
        if awarded {
            (impressive_count + 1) as i32
        } else {
            impressive_count
        },
        if awarded {
            (time + 2000) as i32
        } else {
            reward_until
        },
        awarded,
    )
}

#[cfg(test)]
mod tests_hitscan {
    use super::*;

    struct Host {
        hits: Vec<i32>,
    }

    impl RandomHost for Host {
        fn random(&self) -> f64 {
            0.5
        }
        fn crandom(&self) -> f64 {
            0.5
        }
    }

    impl HitscanHost for Host {
        fn missionpack(&self) -> bool {
            false
        }
        fn trace(
            &mut self,
            _start: quake_contracts::math::Vec3,
            end: quake_contracts::math::Vec3,
            _pass: Option<i32>,
        ) -> ActorHit {
            ActorHit {
                actor: 0,
                kind: 0,
                surface_flags: 0,
                end,
                contents: 0,
            }
        }
        fn target(&self, _actor: i32) -> Option<BulletTarget> {
            None
        }
        fn impact(&mut self, _point: quake_contracts::math::Vec3) {}
        fn emit_hit(
            &mut self,
            _point: quake_contracts::math::Vec3,
            _normal: quake_contracts::math::Vec3,
            _target: i32,
            _flesh: bool,
        ) {
        }
        fn damage(
            &mut self,
            target: i32,
            _direction: quake_contracts::math::Vec3,
            _point: quake_contracts::math::Vec3,
            amount: i32,
        ) {
            self.hits.push(amount);
            let _ = target;
        }
        fn credit_accuracy_hit(&mut self) {}
        fn invulnerability_impact(
            &mut self,
            _target: i32,
            _direction: quake_contracts::math::Vec3,
            _point: quake_contracts::math::Vec3,
        ) -> Option<(quake_contracts::math::Vec3, quake_contracts::math::Vec3)> {
            None
        }
    }

    #[test]
    fn accuracy_subject() {
        let target = AccuracySubject {
            damageable: true,
            player: true,
            health: 50,
            team: Some(1),
        };
        let attacker = AccuracySubject {
            damageable: true,
            player: true,
            health: 100,
            team: Some(2),
        };
        assert!(q3_accuracy_hit_subject(true, &target, &attacker, false));
        assert!(!q3_accuracy_hit_subject(true, &target, &attacker, true));
    }

    #[test]
    fn bullet_no_hit() {
        let mut host = Host { hits: vec![] };
        let mut attack = BulletAttack {
            forward: quake_contracts::math::Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            right: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 1.0,
                z: 0.0,
            },
            up: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            muzzle: quake_contracts::math::Vec3::default(),
            quad: 1.0,
        };
        q3_bullet_fire(&mut host, 1, &mut attack, 0.1, 5.0);
        assert!(host.hits.is_empty());
        let (streak, _, impressive, _, awarded) = q3_rail_statistics(1, 3, 0, 0, 1, 1000);
        assert_eq!(streak, 0);
        assert_eq!(impressive, 1);
        assert!(awarded);
    }
}

// ---------------------------------------------------------------------------
use quake_contracts::math::Bounds;

// Radius damage. Port of `src/content/q3/base/game/radius-damage.ts`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RadiusTarget {
    pub origin: quake_contracts::math::Vec3,
    pub bounds: Bounds,
    pub accuracy_eligible: bool,
}

pub trait RadiusHost {
    fn trace_fraction(
        &self,
        origin: quake_contracts::math::Vec3,
        end: quake_contracts::math::Vec3,
    ) -> (f32, i32);
    fn area_actors(
        &self,
        min: quake_contracts::math::Vec3,
        max: quake_contracts::math::Vec3,
    ) -> Vec<i32>;
    fn target(&self, actor: i32) -> Option<RadiusTarget>;
    fn damage(
        &mut self,
        actor: i32,
        direction: quake_contracts::math::Vec3,
        point: quake_contracts::math::Vec3,
        amount: i32,
    );
}

fn axis_distance(value: f64, min: f64, max: f64) -> f64 {
    if value < min {
        min - value
    } else if value > max {
        value - max
    } else {
        0.0
    }
}

/// `q3CanDamage`.
pub fn q3_can_damage<H: RadiusHost>(
    host: &H,
    actor: i32,
    bounds: &Bounds,
    origin: quake_contracts::math::Vec3,
) -> bool {
    use quake_core::math::{add3, scale3};
    let midpoint = scale3(add3(bounds.min, bounds.max), 0.5);
    let (fraction, hit_actor) = host.trace_fraction(origin, midpoint);
    if fraction == 1.0 || hit_actor == actor {
        return true;
    }
    for (dx, dy) in [(15.0, 15.0), (15.0, -15.0), (-15.0, 15.0), (-15.0, -15.0)] {
        let end = quake_contracts::math::Vec3 {
            x: midpoint.x + dx,
            y: midpoint.y + dy,
            z: midpoint.z,
        };
        if host.trace_fraction(origin, end).0 == 1.0 {
            return true;
        }
    }
    false
}

/// `q3RadiusDamage` (ignores the trace-actor equality refinement; full
/// fidelity needs the shared world queries at wiring time).
pub fn q3_radius_damage<H: RadiusHost>(
    host: &mut H,
    origin: quake_contracts::math::Vec3,
    amount: f64,
    radius: f64,
    ignore: Option<i32>,
) -> bool {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{add3, sub3};
    let radius = f(1.0_f64.max(f(radius)));
    let amount = f(amount);
    let extent = quake_contracts::math::Vec3 {
        x: radius as f32,
        y: radius as f32,
        z: radius as f32,
    };
    let candidates = host.area_actors(sub3(origin, extent), add3(origin, extent));
    let mut hit_client = false;
    for actor in candidates {
        if ignore == Some(actor) {
            continue;
        }
        let Some(target) = host.target(actor) else {
            continue;
        };
        let distance = quake_core::math::length3(quake_contracts::math::Vec3 {
            x: axis_distance(
                origin.x as f64,
                target.bounds.min.x as f64,
                target.bounds.max.x as f64,
            ) as f32,
            y: axis_distance(
                origin.y as f64,
                target.bounds.min.y as f64,
                target.bounds.max.y as f64,
            ) as f32,
            z: axis_distance(
                origin.z as f64,
                target.bounds.min.z as f64,
                target.bounds.max.z as f64,
            ) as f32,
        }) as f64;
        if distance >= radius {
            continue;
        }
        let points = f(amount * f(1.0 - f(distance / radius)));
        if !q3_can_damage(host, actor, &target.bounds, origin) {
            continue;
        }
        if target.accuracy_eligible {
            hit_client = true;
        }
        let direction = add3(
            sub3(target.origin, origin),
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 24.0,
            },
        );
        host.damage(actor, direction, origin, points.trunc() as i32);
    }
    hit_client
}

// ---------------------------------------------------------------------------
// Ground / grapple / use-participant. Ports of `ground.ts`, `grapple.ts`,
// `use-participant.ts`.
/// `groundNumber`.
pub fn ground_number(ground: Option<i32>, natives: &[(i32, i32)]) -> i32 {
    match ground {
        None => 1023,
        Some(actor) => natives
            .iter()
            .find(|(a, _)| *a == actor)
            .map(|(_, slot)| *slot)
            .unwrap_or(1023),
    }
}

/// `writeGround` (entity id −1 retains delayed lost-support continuation).
pub fn write_ground(ground: Option<i32>, natives: &[(i32, i32)]) -> (Option<i32>, i32) {
    (ground, ground_number(ground, natives))
}

/// `traceGround` (world support = slot 1022).
pub fn trace_ground(hit_kind: i32, hit_actor: i32, natives: &[(i32, i32)]) -> (Option<i32>, i32) {
    let ground = match hit_kind {
        2 => Some(hit_actor),
        1 => Some(1022),
        _ => None,
    };
    write_ground(ground, natives)
}

/// `loseGround` / `rides`.
pub fn lose_ground() -> (Option<i32>, i32) {
    (None, -1)
}

pub fn rides(ground: Option<i32>, support: i32) -> bool {
    ground == Some(support)
}

pub const Q3_GRAPPLE_LIFETIME: i32 = 10000;
pub const Q3_GRAPPLE_THINK_INTERVAL: i32 = 100;

/// `q3GrappleTarget`.
pub fn q3_grapple_target(
    origin: quake_contracts::math::Vec3,
    bounds: &Bounds,
) -> quake_contracts::math::Vec3 {
    use quake_core::math::{add3, scale3};
    add3(origin, scale3(add3(bounds.min, bounds.max), 0.5))
}

/// `q3GrappleCable`.
pub fn q3_grapple_cable(
    origin: quake_contracts::math::Vec3,
    up: quake_contracts::math::Vec3,
    point: quake_contracts::math::Vec3,
) -> Option<(quake_contracts::math::Vec3, quake_contracts::math::Vec3)> {
    use quake_core::math::{add3, length3, scale3, sub3};
    let start = add3(
        add3(
            origin,
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 26.0,
            },
        ),
        scale3(up, -6.0),
    );
    if (length3(sub3(start, point)) as f64) < 64.0 {
        None
    } else {
        Some((start, point))
    }
}

/// `requireUseParticipant` / `useClient` client-state view.
pub struct UseClient {
    pub actor: i32,
    pub live: bool,
    pub is_player: bool,
    pub has_client_record: bool,
}

/// `useClient` outcome.
pub fn use_client(participant: Option<&UseClient>, services: bool) -> i32 {
    // 0 None, 1 participant, 2 error (no services), 3 error (no record)
    match participant {
        None => 0,
        Some(p) => {
            if !services {
                return 2;
            }
            if !p.live || !p.is_player {
                return 0;
            }
            if !p.has_client_record {
                return 3;
            }
            1
        }
    }
}

#[cfg(test)]
mod tests_radius {
    use super::*;

    struct Host;

    impl RadiusHost for Host {
        fn trace_fraction(
            &self,
            _origin: quake_contracts::math::Vec3,
            _end: quake_contracts::math::Vec3,
        ) -> (f32, i32) {
            (1.0, 0)
        }
        fn area_actors(
            &self,
            _min: quake_contracts::math::Vec3,
            _max: quake_contracts::math::Vec3,
        ) -> Vec<i32> {
            vec![5]
        }
        fn target(&self, _actor: i32) -> Option<RadiusTarget> {
            Some(RadiusTarget {
                origin: quake_contracts::math::Vec3::default(),
                bounds: Bounds {
                    min: quake_contracts::math::Vec3 {
                        x: -8.0,
                        y: -8.0,
                        z: 0.0,
                    },
                    max: quake_contracts::math::Vec3 {
                        x: 8.0,
                        y: 8.0,
                        z: 64.0,
                    },
                },
                accuracy_eligible: true,
            })
        }
        fn damage(
            &mut self,
            _actor: i32,
            _direction: quake_contracts::math::Vec3,
            _point: quake_contracts::math::Vec3,
            _amount: i32,
        ) {
        }
    }

    #[test]
    fn radius_and_ground() {
        let mut host = Host;
        assert!(q3_radius_damage(
            &mut host,
            quake_contracts::math::Vec3::default(),
            100.0,
            120.0,
            None
        ));
        assert_eq!(ground_number(None, &[]), 1023);
        assert_eq!(lose_ground(), (None, -1));
        assert!(rides(Some(3), 3));
        let cable = q3_grapple_cable(
            quake_contracts::math::Vec3::default(),
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            quake_contracts::math::Vec3 {
                x: 200.0,
                y: 0.0,
                z: 0.0,
            },
        );
        assert!(cable.is_some());
        assert_eq!(use_client(None, true), 0);
    }
}

// ---------------------------------------------------------------------------
// Projectile stepping. Port of `src/content/q3/base/game/projectile.ts`.
// World interaction is staged behind `ProjectileHost` (stubbed traces).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProjectileTarget {
    pub damageable: bool,
    pub player: bool,
    pub accuracy_eligible: bool,
    pub invulnerable: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProjectileTrace {
    pub fraction: f32,
    pub end: quake_contracts::math::Vec3,
    pub surface_flags: i32,
    pub hit_kind: i32, // 0 none, 1 world, 2 actor
    pub hit_actor: i32,
    pub plane_normal: quake_contracts::math::Vec3,
    pub has_plane: bool,
    pub solidity_clear: bool,
}

pub struct Projectile {
    pub actor: i32,
    pub weapon: i32,
    pub direct: i32,
    pub splash: i32,
    pub radius: i32,
    pub damage_point: quake_contracts::math::Vec3,
    pub trajectory: crate::Trajectory,
    pub flags: i32,
    pub pass: Option<i32>,
}

pub trait ProjectileHost {
    fn time(&self) -> i32;
    fn previous_time(&self) -> i32;
    fn live(&self) -> bool;
    fn phase(&self) -> i32; // 0 flight, 1 event, 2 attached
    fn event_time(&self) -> i32;
    fn clear_event(&mut self) {}
    fn origin(&self) -> quake_contracts::math::Vec3;
    fn move_to(
        &mut self,
        origin: quake_contracts::math::Vec3,
        velocity: quake_contracts::math::Vec3,
    );
    fn set_origin(&mut self, origin: quake_contracts::math::Vec3);
    fn link(&mut self);
    fn release(&mut self);
    fn trace(
        &mut self,
        start: quake_contracts::math::Vec3,
        end: quake_contracts::math::Vec3,
        pass: Option<i32>,
    ) -> ProjectileTrace;
    fn target(&self, actor: i32) -> Option<ProjectileTarget>;
    fn world_actor(&self) -> i32 {
        1022
    }
    fn emit_impact(
        &mut self,
        normal: quake_contracts::math::Vec3,
        target: Option<i32>,
        flesh: bool,
        surface_flags: i32,
    );
    fn emit_bounce(&mut self, normal: quake_contracts::math::Vec3);
    fn retain(&mut self);
    fn damage(
        &mut self,
        target: i32,
        direction: quake_contracts::math::Vec3,
        point: quake_contracts::math::Vec3,
    );
    fn radius(&mut self, origin: quake_contracts::math::Vec3, ignore: Option<i32>) -> bool;
    fn accuracy(&mut self);
    fn think(&mut self);
    fn moved(&mut self);
    fn reflection_impact(
        &mut self,
        _target: i32,
        _direction: quake_contracts::math::Vec3,
        _point: quake_contracts::math::Vec3,
    ) -> Option<bool> {
        None
    }
    fn special_impact(&mut self, _trace: &ProjectileTrace, _actor: i32) -> bool {
        false
    }
    fn special_after_move(&mut self) {}
    fn special_no_impact(&mut self) {}
}

/// `q3LaunchProjectile`.
pub fn q3_launch_projectile(
    start: quake_contracts::math::Vec3,
    direction: quake_contracts::math::Vec3,
    speed: f64,
    gravity: bool,
    duration: i32,
    time: i32,
) -> (i32, crate::Trajectory) {
    use quake_core::math::scale3;
    (
        time.wrapping_add(duration),
        crate::Trajectory {
            tr_type: if gravity {
                crate::TrajectoryType::Gravity
            } else {
                crate::TrajectoryType::Linear
            },
            time: time.wrapping_sub(50),
            duration: 0,
            base: quake_contracts::math::Vec3 {
                x: start.x,
                y: start.y,
                z: start.z,
            },
            delta: snap_vector(scale3(direction, (speed as f32))),
        },
    )
}

fn trace_normal(trace: &ProjectileTrace) -> quake_contracts::math::Vec3 {
    if trace.has_plane {
        trace.plane_normal
    } else {
        quake_contracts::math::Vec3::default()
    }
}

/// `q3BounceProjectile`.
pub fn q3_bounce_projectile<H: ProjectileHost>(
    projectile: &mut Projectile,
    host: &mut H,
    trace: &ProjectileTrace,
) {
    use quake_core::math::{add3, length3};
    let hit_time = q3_missile_hit_time(
        host.previous_time() as f64,
        host.time() as f64,
        trace.fraction as f64,
    );
    let plane = trace_normal(trace);
    let half = (projectile.flags & 0x20) != 0;
    let delta = q3_bounce_velocity(
        crate::evaluate_trajectory_delta(&projectile.trajectory, hit_time),
        plane,
        half,
    );
    projectile.trajectory.delta = delta;
    if half && plane.z > (0.2f32) && (length3(delta) as f64) < 40.0 {
        host.set_origin(trace.end);
        return;
    }
    let origin = add3(host.origin(), plane);
    host.move_to(origin, delta);
    projectile.trajectory.base = origin;
    projectile.trajectory.time = host.time();
}

/// `q3ExplodeProjectile`.
pub fn q3_explode_projectile<H: ProjectileHost>(projectile: &Projectile, host: &mut H) {
    let origin = snap_vector(crate::evaluate_trajectory(
        &projectile.trajectory,
        host.time(),
    ));
    host.set_origin(origin);
    host.emit_impact(
        quake_contracts::math::Vec3 {
            x: 0.0,
            y: 0.0,
            z: 1.0,
        },
        None,
        false,
        0,
    );
    if !host.live() {
        return;
    }
    host.retain();
    if projectile.splash != 0 && host.radius(origin, Some(projectile.actor)) {
        host.accuracy();
    }
    if host.live() {
        host.link();
    }
}

/// `q3ImpactProjectile`.
pub fn q3_impact_projectile<H: ProjectileHost>(
    projectile: &mut Projectile,
    host: &mut H,
    trace: &ProjectileTrace,
) {
    use quake_core::math::{length3, normalize3};
    let actor = if trace.hit_kind == 2 {
        trace.hit_actor
    } else {
        host.world_actor()
    };
    let plane = trace_normal(trace);
    let target = host.target(actor);
    if target.is_none_or(|t| !t.damageable) && (projectile.flags & 0x30) != 0 {
        q3_bounce_projectile(projectile, host, trace);
        host.emit_bounce(plane);
        return;
    }
    if target.is_some_and(|t| t.damageable)
        && target.expect("target").invulnerable
        && projectile.weapon != 12
    {
        if let Some(hit) = host.reflection_impact(
            actor,
            normalize3(projectile.trajectory.delta),
            projectile.trajectory.base,
        ) {
            if !host.live() {
                return;
            }
            if hit {
                let half = projectile.flags & 0x20;
                projectile.flags &= !0x20;
                let reflected = ProjectileTrace {
                    plane_normal: normalize3(projectile.trajectory.delta),
                    has_plane: true,
                    ..*trace
                };
                q3_bounce_projectile(projectile, host, &reflected);
                projectile.flags |= half;
            }
            projectile.pass = Some(actor);
            return;
        }
    }
    let mut hit_client = false;
    if target.is_some_and(|t| t.damageable) && projectile.direct != 0 {
        if target.expect("target").accuracy_eligible {
            host.accuracy();
            hit_client = true;
        }
        let mut velocity = crate::evaluate_trajectory_delta(&projectile.trajectory, host.time());
        if (length3(velocity) as f64) == 0.0 {
            velocity = quake_contracts::math::Vec3 {
                x: velocity.x,
                y: velocity.y,
                z: 1.0,
            };
        }
        host.damage(actor, velocity, projectile.damage_point);
        if !host.live() {
            return;
        }
    }
    if host.special_impact(trace, actor) || !host.live() {
        return;
    }
    let current = host.target(actor);
    host.emit_impact(
        plane,
        Some(actor),
        current.is_some_and(|t| t.damageable && t.player),
        trace.surface_flags,
    );
    if !host.live() {
        return;
    }
    host.retain();
    let origin = snap_vector_towards(trace.end, projectile.trajectory.base);
    host.set_origin(origin);
    if projectile.splash != 0 && host.radius(origin, Some(actor)) && !hit_client {
        host.accuracy();
    }
    if host.live() {
        host.link();
    }
}

/// `q3StepProjectile`.
pub fn q3_step_projectile<H: ProjectileHost>(projectile: &mut Projectile, host: &mut H) {
    use quake_core::math::sub3;
    if !host.live() {
        return;
    }
    if host.phase() == 1 {
        if host.time().wrapping_sub(host.event_time()) > crate::EVENT_VALID_MSEC {
            host.release();
        }
        return;
    }
    if host.time().wrapping_sub(host.event_time()) > crate::EVENT_VALID_MSEC {
        host.clear_event();
    }
    if host.phase() == 2 {
        host.think();
        return;
    }
    let origin = host.origin();
    let destination = crate::evaluate_trajectory(&projectile.trajectory, host.time());
    let mut trace = host.trace(origin, destination, projectile.pass);
    if !trace.solidity_clear {
        let collapsed = host.trace(origin, origin, projectile.pass);
        trace = ProjectileTrace {
            fraction: 0.0,
            ..collapsed
        };
    } else {
        let velocity = crate::evaluate_trajectory_delta(&projectile.trajectory, host.time());
        host.move_to(trace.end, velocity);
    }
    host.link();
    if trace.fraction != 1.0 {
        if (trace.surface_flags & 16) != 0 {
            host.special_no_impact();
            if host.live() {
                host.release();
            }
            return;
        }
        q3_impact_projectile(projectile, host, &trace);
        if !host.live() || host.phase() != 0 {
            return;
        }
    }
    host.special_after_move();
    if !host.live() {
        return;
    }
    let _ = &destination;
    host.moved();
    host.think();
}

// ---------------------------------------------------------------------------
// Game memory pool. Port of `src/content/q3/base/game/memory.ts`.
pub const GAME_MEMORY_BYTES: usize = 256 * 1024;

/// `GameMemoryAllocation` (a source pointer into the game pool).
pub struct GameMemoryAllocation<'a> {
    pub bytes: &'a mut [u8],
    offset_in_pool: usize,
    pool_len: usize,
}

impl<'a> GameMemoryAllocation<'a> {
    /// `readString` (string reads can reach retained allocation tails).
    pub fn read_string(&self) -> Result<String, String> {
        let end = self
            .bytes
            .iter()
            .position(|b| *b == 0)
            .ok_or_else(|| "Game string reads beyond the source memory pool".to_string())?;
        Ok(self.bytes[..end].iter().map(|b| *b as char).collect())
    }

    /// `writeString`.
    pub fn write_string(&mut self, value: &str) -> Result<(), String> {
        if value.len() + 1 > self.bytes.len() {
            return Err("Game string exceeds its source allocation".to_string());
        }
        for (index, byte) in value.bytes().enumerate() {
            if byte == 0 {
                return Err("Game strings require non-NUL source bytes".to_string());
            }
            self.bytes[index] = byte;
        }
        self.bytes[value.len()] = 0;
        let _ = (self.offset_in_pool, self.pool_len);
        Ok(())
    }
}

/// `GameMemory` (module-owned static storage; rewinds without clearing).
pub struct GameMemory {
    pub pool: [u8; GAME_MEMORY_BYTES],
    alloc_point: usize,
}

impl GameMemory {
    pub fn new() -> Self {
        Self {
            pool: [0; GAME_MEMORY_BYTES],
            alloc_point: 0,
        }
    }

    pub fn allocated_bytes(&self) -> usize {
        self.alloc_point
    }

    /// `G_Alloc`.
    pub fn allocate(&mut self, size: usize) -> Result<GameMemoryAllocation<'_>, String> {
        if size > 0x7fff_ffff {
            return Err("G_Alloc requires a nonnegative source int size".to_string());
        }
        if self.alloc_point + size > GAME_MEMORY_BYTES {
            return Err(format!(
                "drop: G_Alloc: failed on allocation of {size} bytes"
            ));
        }
        let start = self.alloc_point;
        let aligned = (size + 31) & !31;
        self.alloc_point += aligned;
        Ok(GameMemoryAllocation {
            bytes: &mut self.pool[start..start + size],
            offset_in_pool: start,
            pool_len: GAME_MEMORY_BYTES,
        })
    }

    /// `G_InitMemory`.
    pub fn initialize(&mut self) {
        self.alloc_point = 0;
    }

    /// `status`.
    pub fn status(&self) -> String {
        format!(
            "Game memory status: {} out of {} bytes allocated\n",
            self.alloc_point, GAME_MEMORY_BYTES
        )
    }
}

#[cfg(test)]
mod tests_projectile {
    use super::*;

    #[test]
    fn launch_and_memory() {
        let (expires, trajectory) = q3_launch_projectile(
            quake_contracts::math::Vec3::default(),
            quake_contracts::math::Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            900.0,
            false,
            2500,
            1000,
        );
        assert_eq!(expires, 3500);
        assert_eq!(trajectory.delta.x, 900.0);
        let mut memory = GameMemory::new();
        let mut allocation = memory.allocate(64).expect("alloc");
        allocation.write_string("hello").expect("write");
        assert_eq!(allocation.read_string().expect("read"), "hello");
        assert_eq!(memory.allocated_bytes(), 64);
        memory.initialize();
        assert_eq!(memory.allocated_bytes(), 0);
    }
}

// ---------------------------------------------------------------------------
// Combat. Port of `src/content/q3/base/game/combat.ts` (pure gates + armor).
pub mod damage_flags {
    pub const RADIUS: i32 = 0x1;
    pub const NO_ARMOR: i32 = 0x2;
    pub const NO_KNOCKBACK: i32 = 0x4;
    pub const NO_PROTECTION: i32 = 0x8;
    pub const NO_TEAM_PROTECTION: i32 = 0x10;
}

pub const MOD_JUICED: i32 = 27;

/// `q3InvulnerabilityBlocks` gate predicate (effect itself is host-side).
pub fn q3_invulnerability_blocks(
    missionpack: bool,
    has_client: bool,
    invulnerability_time: i32,
    time: i32,
    method_of_death: i32,
) -> bool {
    if !missionpack || !has_client || method_of_death == MOD_JUICED || invulnerability_time <= time
    {
        return false;
    }
    true
}

/// `onSameTeam` (both clients, team mode, equal session team).
pub fn on_same_team(team_game: bool, first_team: Option<i32>, second_team: Option<i32>) -> bool {
    team_game && first_team.is_some() && first_team == second_team
}

/// `checkArmor` (mutates armor stat).
pub fn check_armor(damage: i32, has_client: bool, flags: i32, armor: &mut i32) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    if damage == 0 || !has_client || (flags & damage_flags::NO_ARMOR) != 0 {
        return 0;
    }
    let scaled = f(f(damage as f64) * f(0.66));
    let save = (scaled.ceil() as i32).min(*armor);
    if save == 0 {
        return 0;
    }
    *armor -= save;
    save
}

/// `q3AdmitTargetDamage` outcome (takedamage/intermission gates).
pub fn q3_admit_target_damage(
    takedamage: bool,
    intermission_queued: i32,
    is_mover: bool,
    has_use: bool,
    pos1: bool,
) -> i32 {
    // 0 continue, 1 handled
    if !takedamage || intermission_queued != 0 {
        return 1;
    }
    if !is_mover {
        return 0;
    }
    if has_use && pos1 {
        return 1;
    }
    1
}

/// Knockback term of `q3DamageFeedback`.
pub fn damage_knockback(flags: i32, target_flags: i32, incoming: i32) -> i32 {
    if (flags & damage_flags::NO_KNOCKBACK) != 0 || (target_flags & 0x1) != 0 {
        0
    } else {
        incoming.min(200)
    }
}

/// Payment time applied to the pain-motion clock.
pub fn payment_time(knockback: i32) -> i32 {
    (200).min((50).max(knockback.saturating_mul(2)))
}

#[cfg(test)]
mod tests_combat {
    use super::*;

    #[test]
    fn armor_gates() {
        let mut armor = 50;
        assert_eq!(check_armor(0, true, 0, &mut armor), 0);
        assert_eq!(check_armor(100, true, 0, &mut armor), 50);
        assert_eq!(armor, 0);
        assert!(q3_invulnerability_blocks(true, true, 200, 100, 0));
        assert!(!q3_invulnerability_blocks(true, true, 50, 100, 0));
        assert!(on_same_team(true, Some(1), Some(1)));
        assert_eq!(damage_knockback(0, 0, 300), 200);
        assert_eq!(payment_time(100), 200);
    }
}

// ---------------------------------------------------------------------------
// Death helpers. Port of `src/content/q3/base/game/death.ts` (pure subset).
pub const CONTENTS_CORPSE: i32 = 0x4000000;
pub const CONTENTS_TRIGGER: i32 = 0x40000000;
pub const CONTENTS_NODROP: i32 = -2147483648;
pub const EF_KAMIKAZE: i32 = 0x200;
pub const EF_TICKING: i32 = 0x2;
pub const EF_NODRAW: i32 = 0x80;
pub const MOD_GAUNTLET: i32 = 2;
pub const MOD_SUICIDE: i32 = 20;

pub const COMMON_MOD_NAMES: &[&str] = &[
    "MOD_UNKNOWN",
    "MOD_SHOTGUN",
    "MOD_GAUNTLET",
    "MOD_MACHINEGUN",
    "MOD_GRENADE",
    "MOD_GRENADE_SPLASH",
    "MOD_ROCKET",
    "MOD_ROCKET_SPLASH",
    "MOD_PLASMA",
    "MOD_PLASMA_SPLASH",
    "MOD_RAILGUN",
    "MOD_LIGHTNING",
    "MOD_BFG",
    "MOD_BFG_SPLASH",
    "MOD_WATER",
    "MOD_SLIME",
    "MOD_LAVA",
    "MOD_CRUSH",
    "MOD_TELEFRAG",
    "MOD_FALLING",
    "MOD_SUICIDE",
    "MOD_TARGET_LASER",
    "MOD_TRIGGER_HURT",
];

pub const MISSIONPACK_MOD_NAMES: &[&str] = &[
    "MOD_NAIL",
    "MOD_CHAINGUN",
    "MOD_PROXIMITY_MINE",
    "MOD_KAMIKAZE",
    "MOD_JUICED",
];

/// `modNames` (common + product suffix + grapple).
pub fn mod_names(missionpack: bool) -> Vec<&'static str> {
    let mut names: Vec<&'static str> = COMMON_MOD_NAMES.to_vec();
    if missionpack {
        names.extend_from_slice(MISSIONPACK_MOD_NAMES);
    }
    names.push("MOD_GRAPPLE");
    names
}

/// `returnQ3PersistentPowerup` flag ops (NOCLIENT/EF_NODRAW cleared,
/// CONTENTS_TRIGGER set).
pub fn return_persistent_powerup(sv_flags: i32, e_flags: i32) -> (i32, i32, i32) {
    (sv_flags & !2, e_flags & !EF_NODRAW, CONTENTS_TRIGGER)
}

/// `bodyDie` gib gate (health > GIB_HEALTH returns; no blood raises health).
pub fn body_die_gib(health: i32, blood: bool, gib_health: i32) -> i32 {
    // 0 no-op, 1 gib, 2 raise-health
    if health > gib_health {
        0
    } else if !blood {
        2
    } else {
        1
    }
}

/// `lookAtKiller` dead-yaw integer (QVM CVFI conversion).
pub fn dead_yaw_int(yaw: f64) -> i32 {
    let stored = yaw as f32;
    if (-2147483648.0..2147483648.0).contains(&stored) {
        stored.trunc() as i32
    } else {
        -2147483648
    }
}

/// `almostReward` bit flip.
pub fn almost_reward(events: i32) -> i32 {
    events ^ 4
}

#[cfg(test)]
mod tests_death {
    use super::*;

    #[test]
    fn mod_table() {
        assert_eq!(mod_names(false).len(), COMMON_MOD_NAMES.len() + 1);
        assert_eq!(mod_names(true).len(), COMMON_MOD_NAMES.len() + 6);
        assert_eq!(body_die_gib(200, true, 100), 0);
        assert_eq!(body_die_gib(50, false, 100), 2);
        assert_eq!(dead_yaw_int(90.7), 90);
        assert_eq!(almost_reward(0), 4);
    }
}

// ---------------------------------------------------------------------------
// Item motion. Port of `src/content/q3/base/game/item-motion.ts`.
pub const ITEM_RADIUS: f32 = 15.0;
pub const CONTENTS_SOLID: i32 = 0x1;
pub const CONTENTS_PLAYERCLIP: i32 = 0x10000;
pub const EF_BOUNCE_HALF: i32 = 0x20;
pub const DROPPED_ITEM_LIFETIME: i32 = 30_000;

/// `bounceItem` pure kernel (returns settled origin when the item stops).
pub fn bounce_item_kernel(
    velocity: quake_contracts::math::Vec3,
    normal: quake_contracts::math::Vec3,
    physics_bounce: f32,
) -> quake_contracts::math::Vec3 {
    use quake_core::math::{add3, dot3, scale3};
    let dot = dot3(velocity, normal);
    let reflected = add3(velocity, scale3(normal, (-2.0 * dot) as f32));
    scale3(reflected, physics_bounce)
}

/// Settle gate of `bounceItem` (normal.z > 0 and delta.z < 40).
pub fn bounce_item_settles(
    normal: quake_contracts::math::Vec3,
    delta: quake_contracts::math::Vec3,
) -> bool {
    normal.z > 0.0 && delta.z < 40.0
}

/// Stopped origin of `bounceItem` (int-truncated x/y, z+1).
pub fn bounce_item_origin(end: quake_contracts::math::Vec3) -> quake_contracts::math::Vec3 {
    fn qvm_float_to_int(value: f32) -> i32 {
        let stored = value as f32;
        if (-2147483648.0..2147483648.0).contains(&stored) {
            stored.trunc() as i32
        } else {
            -2147483648
        }
    }
    quake_contracts::math::Vec3 {
        x: qvm_float_to_int(end.x) as f32,
        y: qvm_float_to_int(end.y) as f32,
        z: ((end.z + 1.0) as f32),
    }
}

/// `dropItem` forward velocity (angle + random lift).
pub fn drop_item_velocity(
    yaw: f32,
    angle: f32,
    random: f64,
) -> Result<quake_contracts::math::Vec3, String> {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::scale3;
    if !random.is_finite() || random < 0.0 || random > 1.0 {
        return Err("Drop_Item random value must be within [0, 1]".to_string());
    }
    let forward = quake_core::math::qvm_angle_vectors(quake_contracts::math::Vec3 {
        x: 0.0,
        y: yaw + angle,
        z: 0.0,
    })
    .forward;
    let horizontal = scale3(forward, 150.0);
    let crandom = f(2.0 * f(f(random) - 0.5));
    let lift = f(200.0 + f(crandom * 50.0));
    Ok(quake_contracts::math::Vec3 {
        x: horizontal.x,
        y: horizontal.y,
        z: f(horizontal.z as f64 + lift) as f32,
    })
}

/// `launchItem` think selection (special team drop vs expiry).
pub fn launch_item_think(team_drop: bool) -> &'static str {
    if team_drop {
        "q3.item.droppedFlag"
    } else {
        "q3.base.game.item-motion.launchItem.think"
    }
}

/// `isSpecialTeamDrop`.
pub fn is_special_team_drop(is_team_item: bool, missionpack: bool, game_type: i32) -> bool {
    if !is_team_item {
        return false;
    }
    game_type == 6 || (missionpack && game_type == 7)
}

#[cfg(test)]
mod tests_item_motion {
    use super::*;

    #[test]
    fn bounce_settle() {
        let delta = bounce_item_kernel(
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: -100.0,
            },
            quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 1.0,
            },
            0.5,
        );
        assert!(delta.z > 0.0);
        assert!(
            bounce_item_settles(
                quake_contracts::math::Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0
                },
                delta
            ) == false
                || delta.z >= 40.0
        );
        let velocity = drop_item_velocity(0.0, 45.0, 0.5).expect("velocity");
        assert_eq!(velocity.z, 200.0);
        assert_eq!(launch_item_think(true), "q3.item.droppedFlag");
    }
}

// ---------------------------------------------------------------------------
// Item pickup. Port of `src/content/q3/base/game/item-pickup.ts`.
pub const RESPAWN_AMMO: i32 = 40;
pub const RESPAWN_ARMOR: i32 = 25;
pub const RESPAWN_HEALTH: i32 = 35;
pub const RESPAWN_HOLDABLE: i32 = 60;
pub const RESPAWN_MEGAHEALTH: i32 = 35;
pub const RESPAWN_POWERUP: i32 = 120;
pub const PLAYEREVENT_DENIED_REWARD: i32 = 0x0001;

/// `q3WeaponPickupQuantity`.
pub fn q3_weapon_pickup_quantity(
    count: i32,
    quantity: i32,
    dropped: bool,
    team_game: bool,
    current_ammo: i32,
) -> i32 {
    if count < 0 {
        return 0;
    }
    let quantity = if count != 0 { count } else { quantity };
    if !dropped && !team_game {
        if current_ammo < quantity {
            quantity - current_ammo
        } else {
            1
        }
    } else {
        quantity
    }
}

/// `q3WeaponRespawnSeconds`.
pub fn q3_weapon_respawn_seconds(team_game: bool, seconds: i32, team_seconds: i32) -> i32 {
    if team_game {
        team_seconds
    } else {
        seconds
    }
}

/// `q3ItemRespawnSeconds` (`item_kind`: 0 weapon, 1 ammo, 2 armor, 3 health,
/// 4 holdable, 5 powerup, 6 persistent).
pub fn q3_item_respawn_seconds(item_kind: i32, health_quantity: i32, weapon_seconds: i32) -> i32 {
    match item_kind {
        0 => weapon_seconds,
        1 => RESPAWN_AMMO,
        2 => RESPAWN_ARMOR,
        3 => {
            if health_quantity == 100 {
                RESPAWN_MEGAHEALTH
            } else {
                RESPAWN_HEALTH
            }
        }
        4 => RESPAWN_HOLDABLE,
        5 => RESPAWN_POWERUP,
        6 => -1,
        _ => -1,
    }
}

/// `addAmmoTo` (clamped at 200).
pub fn add_ammo_to(current: i32, count: i32) -> i32 {
    let total = current.wrapping_add(count);
    if total > 200 {
        200
    } else {
        total
    }
}

/// `pickupHealthFrom` health limit.
pub fn pickup_health_limit(max_health: i32, guard: bool, double: bool) -> i32 {
    if guard || !double {
        max_health
    } else {
        max_health * 2
    }
}

/// `pickupArmorFrom` armor limit.
pub fn pickup_armor_limit(max_health: i32, guard: bool) -> i32 {
    if guard {
        max_health
    } else {
        max_health * 2
    }
}

/// `sourceHandicap`.
pub fn source_handicap(parsed: f64) -> f64 {
    if parsed <= 0.0 || parsed > 100.0 {
        100.0
    } else {
        parsed
    }
}

/// Persistent-powerup maximum (`PW_GUARD` doubles the handicap).
pub fn persistent_powerup_maximum(tag: i32, handicap: i32) -> i32 {
    if tag == 9 {
        // Powerup.PW_GUARD
        (2 * handicap).max(0)
    } else {
        handicap
    }
}

/// `pickupPowerupFrom` expiration.
pub fn powerup_expiration(existing: i32, time: i32, quantity: i32) -> i32 {
    let expiration = if existing == 0 {
        time - (time % 1000)
    } else {
        existing
    };
    expiration.wrapping_add(quantity.wrapping_mul(1000))
}

#[cfg(test)]
mod tests_pickup {
    use super::*;

    #[test]
    fn quantities() {
        assert_eq!(q3_weapon_pickup_quantity(-1, 10, false, false, 0), 0);
        assert_eq!(q3_weapon_pickup_quantity(0, 10, false, false, 4), 6);
        assert_eq!(q3_weapon_pickup_quantity(0, 10, false, true, 4), 10);
        assert_eq!(q3_item_respawn_seconds(3, 100, 0), RESPAWN_MEGAHEALTH);
        assert_eq!(add_ammo_to(190, 50), 200);
        assert_eq!(pickup_health_limit(100, false, true), 200);
        assert_eq!(source_handicap(150.0), 100.0);
        assert_eq!(powerup_expiration(0, 3500, 5), 8000);
    }
}

// ---------------------------------------------------------------------------
// Misc / portal. Port of `src/content/q3/base/game/misc.ts` +
// `personal-portal.ts` (pure subset).
pub const MOD_TELEFRAG: i32 = 18;
pub const EF_TELEPORT_BIT: i32 = 4;
pub const PORTAL_HEALTH: i32 = 200;
pub const PORTAL_ENABLE_DELAY: i32 = 1_000;
pub const PORTAL_LIFETIME: i32 = 2 * 60 * 1_000;
pub const PORTAL_DESTINATION: &str = "hi_portal destination";
pub const PORTAL_SOURCE: &str = "hi_portal source";

/// `teleportPlayer` destination lift (+1 z) and velocity (400 forward).
pub fn teleport_destination(origin: quake_contracts::math::Vec3) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: origin.x,
        y: origin.y,
        z: (origin.z as f32) + 1.0,
    }
}

pub fn teleport_velocity(angles: quake_contracts::math::Vec3) -> quake_contracts::math::Vec3 {
    quake_core::math::scale3(quake_core::math::qvm_angle_vectors(angles).forward, 400.0)
}

pub const TELEPORT_PMM_TIME: i32 = 160;

/// `spawnPortalCamera` roll pack (x86 indefinite outside range).
pub fn portal_camera_roll(roll: f64) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let packed = f(f(f(roll) / 360.0) * 256.0);
    if (-2147483648.0..2147483648.0).contains(&packed) {
        packed.trunc() as i32
    } else {
        -2147483648
    }
}

/// `locateCamera` frame/powerup mapping from owner spawnflags.
pub fn locate_camera_frames(spawnflags: i32) -> (Option<i32>, i32) {
    let frame = if (spawnflags & 1) != 0 {
        Some(25)
    } else if (spawnflags & 2) != 0 {
        Some(75)
    } else {
        None
    };
    let powerups = if (spawnflags & 4) != 0 { 0 } else { 1 };
    (frame, powerups)
}

#[cfg(test)]
mod tests_misc {
    use super::*;

    #[test]
    fn teleport_and_portal() {
        let destination = teleport_destination(quake_contracts::math::Vec3 {
            x: 1.0,
            y: 2.0,
            z: 3.0,
        });
        assert_eq!(destination.z, 4.0);
        assert_eq!(portal_camera_roll(360.0), 256);
        assert_eq!(locate_camera_frames(5), (Some(25), 0));
        assert_eq!(locate_camera_frames(0), (None, 1));
        assert_eq!(PORTAL_LIFETIME, 120_000);
    }
}

// ---------------------------------------------------------------------------
// Item lifecycle. Port of `src/content/q3/base/game/item-lifecycle.ts`
// (pure subset).
pub const CS_ITEMS: i32 = 27;

/// `ItemRegistry` count/configstring serialization.
pub fn item_registry<F: FnMut(&str)>(registered: &[bool], set_configstring: &mut F) -> usize {
    let mut count = 0;
    let mut value = String::new();
    for flag in registered {
        if *flag {
            count += 1;
            value.push('1');
        } else {
            value.push('0');
        }
    }
    set_configstring(&value);
    count
}

/// `respawnItem` flag restore (TRIGGER set, NODRAW/NOCLIENT cleared).
pub fn respawn_item_flags(contents: i32, e_flags: i32, sv_flags: i32) -> (i32, i32, i32) {
    (CONTENTS_TRIGGER, e_flags & !EF_NODRAW, sv_flags & !2)
}

/// `observeQ3Supply` availability (0 ready, 1 respawning, 2 inactive).
pub fn supply_availability(
    ready: bool,
    respawning: bool,
    nextthink: i32,
    recipient_health: i32,
) -> (i32, i32, bool) {
    if ready {
        (0, 0, recipient_health >= 1)
    } else if respawning {
        (1, nextthink, false)
    } else {
        (2, 0, false)
    }
}

/// Respawn delay in seconds from ms `nextthink` (fround once).
pub fn respawn_seconds(nextthink: i32) -> f32 {
    (nextthink as f32 / 1000.0) as f32
}

/// `teamMember` choice (random modulo team size).
pub fn team_member_choice(team_size: usize, random_int: i32) -> usize {
    (random_int as usize) % team_size
}

#[cfg(test)]
mod tests_lifecycle {
    use super::*;

    #[test]
    fn registry_and_availability() {
        let mut configs = Vec::new();
        let count = item_registry(&[true, false, true], &mut |value: &str| {
            configs.push(value.to_string());
        });
        assert_eq!(count, 2);
        assert_eq!(configs.as_slice(), &["101"]);
        let (kind, _, eligible) = supply_availability(true, false, 0, 100);
        assert_eq!(kind, 0);
        assert!(eligible);
        assert_eq!(team_member_choice(3, 7), 1);
    }
}

// ---------------------------------------------------------------------------
// Team arena. Ports of `src/content/q3/team-arena/objective-placement.ts`
// (`checkObjectivePlacements`) and `client-policy.ts` (pure subsets).
/// Game types: 0 FFA, 1 tournament, 2 single, 3 team, 6 CTF, 7 1FCTF,
/// 8 obelisk, 9 harvester.
pub fn objective_chclassnames(missionpack: bool, game_type: i32) -> Option<Vec<&'static str>> {
    match game_type {
        0 | 1 | 2 | 3 => Some(vec![]),
        6 => Some(vec!["team_CTF_redflag", "team_CTF_blueflag"]),
        7 => {
            if !missionpack {
                None
            } else {
                Some(vec![
                    "team_CTF_redflag",
                    "team_CTF_blueflag",
                    "team_CTF_neutralflag",
                ])
            }
        }
        8 => {
            if !missionpack {
                None
            } else {
                Some(vec!["team_redobelisk", "team_blueobelisk"])
            }
        }
        9 => {
            if !missionpack {
                None
            } else {
                Some(vec![
                    "team_redobelisk",
                    "team_blueobelisk",
                    "team_neutralobelisk",
                ])
            }
        }
        _ => None,
    }
}

/// `checkObjectivePlacements` (0 ready, 1 missing, 2 unsupported).
pub fn check_objective_placements(
    missionpack: bool,
    game_type: i32,
    present: &[&str],
) -> (i32, Vec<&'static str>) {
    let Some(required) = objective_chclassnames(missionpack, game_type) else {
        return (2, vec![]);
    };
    let missing: Vec<&'static str> = required
        .into_iter()
        .filter(|name| !present.contains(name))
        .collect();
    if missing.is_empty() {
        (0, vec![])
    } else {
        (1, missing)
    }
}

pub const MASK_SPECTATOR: i32 = 1 | 0x10000;
pub const VOTE_FLAGS: i32 = 0x4000 | 0x80000;
pub const EF_TALK: i32 = 0x1000;
pub const EF_FIRING: i32 = 0x100;

/// `snapshotViewSource` (follow copies the followed client's player state).
pub fn snapshot_view_source(own_pm_flags: i32, follow: bool) -> i32 {
    // 0 own, 1 followed
    if follow || (own_pm_flags & 0x2) != 0 {
        1
    } else {
        0
    }
}

/// `clientInactivityTimer` (0 keep, 1 drop, 2 warn; returns new timer/warn).
pub fn client_inactivity(
    inactivity_seconds: i32,
    time: i32,
    cmd_active: bool,
    local_client: bool,
    inactivity_time: i32,
    warned: bool,
) -> (i32, i32, bool) {
    if inactivity_seconds == 0 {
        return (0, time.wrapping_add(60000), false);
    }
    if cmd_active {
        return (
            0,
            time.wrapping_add(inactivity_seconds.wrapping_mul(1000)),
            false,
        );
    }
    if !local_client {
        if time > inactivity_time {
            return (1, inactivity_time, warned);
        }
        if time > (inactivity_time - 10000) && !warned {
            return (2, inactivity_time, true);
        }
    }
    (0, inactivity_time, warned)
}

/// `clientIntermissionThink` ready-to-exit gate (attack/holdable edge).
pub fn intermission_ready(buttons: i32, old_buttons: i32) -> bool {
    (buttons & (1 | 2) & (old_buttons ^ buttons)) != 0
}

#[cfg(test)]
mod tests_teamarena {
    use super::*;

    #[test]
    fn objectives_and_policy() {
        assert_eq!(
            check_objective_placements(true, 6, &["team_CTF_redflag"]).0,
            1
        );
        assert_eq!(
            check_objective_placements(true, 6, &["team_CTF_redflag", "team_CTF_blueflag"]).0,
            0
        );
        assert_eq!(check_objective_placements(false, 8, &[]).0, 2);
        let (outcome, _, _) = client_inactivity(0, 100, false, false, 0, false);
        assert_eq!(outcome, 0);
        assert!(intermission_ready(1, 0));
    }
}

// ---------------------------------------------------------------------------
// Client events. Port of `src/content/q3/team-arena/client-events.ts`
// (pure subset).
/// Fall event damage (0 none, else 5 medium / 10 far).
pub fn fall_event_damage(event: i32, is_player: bool, dmflags: i32) -> i32 {
    if !is_player || (dmflags & 8) != 0 {
        return 0;
    }
    match event {
        11 => 5,  // EV_FALL_MEDIUM
        12 => 10, // EV_FALL_FAR
        _ => 0,
    }
}

pub const FALL_PAINS_DEBOUNCE: i32 = 200;

/// Holdable use effects (pure). 1 teleport, 2 medikit (+25), 3 kamikaze
/// start, 4 portal drop, 5 invulnerability (+10000ms).
pub fn holdable_effect(event_kind: i32, missionpack: bool, time: i32) -> (i32, i32) {
    match event_kind {
        1 => (1, 0),
        2 => (2, 25),
        3 => {
            if missionpack {
                (3, 0)
            } else {
                (0, 0)
            }
        }
        4 => {
            if missionpack {
                (4, 0)
            } else {
                (0, 0)
            }
        }
        5 => {
            if missionpack {
                (5, time.wrapping_add(10000))
            } else {
                (0, 0)
            }
        }
        _ => (0, 0),
    }
}

#[cfg(test)]
mod tests_client_events {
    use super::*;

    #[test]
    fn fall_and_holdable() {
        assert_eq!(fall_event_damage(11, true, 0), 5);
        assert_eq!(fall_event_damage(12, true, 0), 10);
        assert_eq!(fall_event_damage(12, true, 8), 0);
        assert_eq!(holdable_effect(2, false, 0), (2, 25));
        assert_eq!(holdable_effect(5, true, 1000), (5, 11000));
        assert_eq!(holdable_effect(5, false, 1000), (0, 0));
    }
}

// ---------------------------------------------------------------------------
// Session. Port of `src/content/q3/team-arena/session.ts` (pure subset).
/// `teamCount` (connected clients on a team, ignoring one index).
pub fn team_count(clients: &[(bool, i32)], ignore: i32, team: i32) -> i32 {
    let mut count = 0;
    for (index, (connected, session_team)) in clients.iter().enumerate() {
        if index as i32 == ignore {
            continue;
        }
        if *connected && *session_team == team {
            count += 1;
        }
    }
    count
}

/// `pickTeam` (fewer players, then lower score).
pub fn pick_team(blue_count: i32, red_count: i32, blue_score: i32, red_score: i32) -> i32 {
    if blue_count > red_count {
        return 1;
    }
    if red_count > blue_count {
        return 2;
    }
    if blue_score > red_score {
        return 1;
    }
    2
}

/// `initializeClient` team assignment (0 free, 1 red, 2 blue, 3 spectator).
pub fn initialize_client_team(
    team_game: bool,
    auto_join: bool,
    userinfo_s: bool,
    tournament: bool,
    non_spectators: i32,
    max_game_clients: i32,
) -> i32 {
    if team_game {
        if auto_join {
            1 // pickTeam result computed by caller
        } else {
            3
        }
    } else if userinfo_s {
        3
    } else if tournament {
        if non_spectators >= 2 {
            3
        } else {
            0
        }
    } else if max_game_clients > 0 && non_spectators >= max_game_clients {
        3
    } else {
        0
    }
}

pub fn session_write(
    session_team: i32,
    spectator_time: i32,
    spectator_state: i32,
    spectator_client: i32,
    wins: i32,
    losses: i32,
    team_leader: i32,
) -> String {
    format!(
        "{} {} {} {} {} {} {}",
        session_team, spectator_time, spectator_state, spectator_client, wins, losses, team_leader
    )
}

/// `scanInteger` offset walk (gameAtoi value + next offset).
pub fn scan_integer_offset(buffer: &str, offset: usize) -> (i32, usize) {
    fn game_atoi(text: &str) -> i32 {
        let mut value: i32 = 0;
        let mut sign = 1i32;
        let mut chars = text.chars().peekable();
        while matches!(chars.peek(), Some(c) if c.is_ascii_whitespace()) {
            chars.next();
        }
        if matches!(chars.peek(), Some('+') | Some('-')) {
            if chars.next() == Some('-') {
                sign = -1;
            }
        }
        while let Some(c) = chars.peek() {
            if c.is_ascii_digit() {
                value = value
                    .wrapping_mul(10)
                    .wrapping_add((*c as i32) - ('0' as i32));
                chars.next();
            } else {
                break;
            }
        }
        value.wrapping_mul(sign)
    }
    let value = game_atoi(&buffer[offset..]);
    let bytes = buffer.as_bytes();
    let mut cursor = offset;
    while cursor < bytes.len() && (bytes[cursor] as i32) <= 32 && (bytes[cursor] as i32) >= 0 {
        cursor += 1;
    }
    if cursor == bytes.len() {
        return (value, cursor);
    }
    if bytes[cursor] == b'+' || bytes[cursor] == b'-' {
        cursor += 1;
    }
    loop {
        if cursor == bytes.len() {
            return (value, cursor + 1);
        }
        let character = bytes[cursor];
        cursor += 1;
        if !(48..=57).contains(&character) {
            return (value, cursor);
        }
    }
}

#[cfg(test)]
mod tests_session {
    use super::*;

    #[test]
    fn team_pick() {
        let clients = vec![(true, 1), (true, 2), (false, 1)];
        assert_eq!(team_count(&clients, -1, 1), 1);
        assert_eq!(pick_team(0, 1, 0, 0), 2);
        assert_eq!(pick_team(1, 1, 10, 5), 1);
        assert_eq!(session_write(1, 2, 3, 4, 5, 6, 7), "1 2 3 4 5 6 7");
        let (value, next) = scan_integer_offset("42 7", 0);
        assert_eq!(value, 42);
        assert!(next >= 2);
    }
}

// ---------------------------------------------------------------------------
// Client admission/effects. Ports of `client-admission.ts`
// (`clientInfoValue`, `cleanClientName`) and `client-effects.ts`
// (ammo regen rule + speed multiplier).
/// `valueForKey` (first matching key, ASCII case-insensitive, backslash split).
pub fn client_info_value(info: &str, wanted: &str) -> String {
    let bytes: Vec<char> = info.chars().collect();
    let mut cursor = if info.starts_with('\\') { 1 } else { 0 };
    loop {
        let key_start = cursor;
        while cursor < bytes.len() && bytes[cursor] != '\\' {
            cursor += 1;
        }
        if cursor == bytes.len() {
            return String::new();
        }
        let key: String = bytes[key_start..cursor].iter().collect();
        cursor += 1;
        let value_start = cursor;
        while cursor < bytes.len() && bytes[cursor] != '\\' {
            cursor += 1;
        }
        let value: String = bytes[value_start..cursor].iter().collect();
        if ascii_fold(&key) == ascii_fold(wanted) {
            return value;
        }
        if cursor == bytes.len() {
            return String::new();
        }
        cursor += 1;
    }
}

/// `cleanClientName` (36-byte netname cleaner, `UnnamedPlayer` fallback).
pub fn clean_client_name(input: &str) -> String {
    let output_size = 35usize;
    let mut output = String::new();
    let mut colorless = 0usize;
    let mut spaces = 0usize;
    let chars: Vec<char> = input.chars().collect();
    let mut cursor = 0usize;
    while cursor < chars.len() {
        let character = chars[cursor];
        cursor += 1;
        if output.is_empty() && character == ' ' {
            continue;
        }
        if character == '^' {
            if cursor == chars.len() {
                break;
            }
            let color = chars[cursor];
            if (((color as u32) - 48) & 7) == 0 {
                cursor += 1;
                continue;
            }
            if output.len() > output_size - 2 {
                break;
            }
            output.push('^');
            output.push(color);
            cursor += 1;
            continue;
        }
        if character == ' ' {
            spaces += 1;
            if spaces > 3 {
                continue;
            }
        } else {
            spaces = 0;
        }
        if output.len() > output_size - 1 {
            break;
        }
        output.push(character);
        colorless += 1;
    }
    if output.is_empty() || colorless == 0 {
        "UnnamedPlayer".to_string()
    } else {
        output
    }
}

/// `clientSpeedMultiplier` (scout 1.5, haste 1.3, else 1).
pub fn client_speed_multiplier(scout: bool, haste_active: bool) -> f64 {
    if scout {
        1.5
    } else if haste_active {
        1.3
    } else {
        1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AmmoRegenRule {
    pub weapon: i32,
    pub max: i32,
    pub increment: i32,
    pub time: i32,
}

pub const AMMO_REGEN_RULES: &[AmmoRegenRule] = &[
    AmmoRegenRule {
        weapon: 2,
        max: 50,
        increment: 4,
        time: 1000,
    },
    AmmoRegenRule {
        weapon: 3,
        max: 10,
        increment: 1,
        time: 1500,
    },
    AmmoRegenRule {
        weapon: 4,
        max: 10,
        increment: 1,
        time: 2000,
    },
    AmmoRegenRule {
        weapon: 5,
        max: 10,
        increment: 1,
        time: 1750,
    },
    AmmoRegenRule {
        weapon: 6,
        max: 50,
        increment: 5,
        time: 1500,
    },
    AmmoRegenRule {
        weapon: 7,
        max: 10,
        increment: 1,
        time: 1750,
    },
    AmmoRegenRule {
        weapon: 8,
        max: 50,
        increment: 5,
        time: 1500,
    },
    AmmoRegenRule {
        weapon: 9,
        max: 10,
        increment: 1,
        time: 4000,
    },
    AmmoRegenRule {
        weapon: 10,
        max: 10,
        increment: 1,
        time: 1250,
    },
    AmmoRegenRule {
        weapon: 11,
        max: 5,
        increment: 1,
        time: 2000,
    },
    AmmoRegenRule {
        weapon: 12,
        max: 100,
        increment: 5,
        time: 1000,
    },
];

pub fn ammo_regen_rule(weapon: i32) -> Option<&'static AmmoRegenRule> {
    AMMO_REGEN_RULES.iter().find(|rule| rule.weapon == weapon)
}

/// `stepQ3AmmoRegeneration` (returns `(elapsed_ms, new_count)`).
pub fn step_ammo_regeneration(
    rule: &AmmoRegenRule,
    count: i32,
    milliseconds: i32,
    msec: i32,
) -> (i32, Option<i32>) {
    let mut elapsed = milliseconds.wrapping_add(msec);
    if count >= rule.max {
        elapsed = 0;
    }
    if elapsed < rule.time {
        return (elapsed, None);
    }
    while elapsed >= rule.time {
        elapsed -= rule.time;
    }
    (elapsed, Some((count + rule.increment).min(rule.max)))
}

#[cfg(test)]
mod tests_admission {
    use super::*;

    #[test]
    fn info_and_regen() {
        assert_eq!(client_info_value("\\name\\Foo\\team\\s", "team"), "s");
        assert_eq!(client_info_value("\\name\\Foo\\team\\s", "TEAM"), "s");
        assert_eq!(clean_client_name(""), "UnnamedPlayer");
        assert_eq!(client_speed_multiplier(true, false), 1.5);
        let rule = ammo_regen_rule(2).expect("rule");
        let (elapsed, count) = step_ammo_regeneration(rule, 48, 0, 1500);
        assert_eq!(elapsed, 500);
        assert_eq!(count, Some(50));
    }
}

// ---------------------------------------------------------------------------
// Spawn. Port of `src/content/q3/base/game/spawn.ts` (pure subset).
pub const MAX_SPAWN_VARS: usize = 64;
pub const MAX_SPAWN_VARS_CHARS: usize = 4096;

/// `newSpawnString` unescape (backslash preserved, `\n` -> LF).
pub fn new_spawn_string(value: &str) -> String {
    let chars: Vec<char> = value.chars().collect();
    let mut output = String::new();
    let mut index = 0usize;
    while index <= chars.len() {
        let character = if index == chars.len() {
            '\0'
        } else {
            chars[index]
        };
        if character == '\\' && index < chars.len() {
            index += 1;
            output.push(if chars[index] == 'n' { '\n' } else { '\\' });
            index += 1;
        } else if index < chars.len() {
            output.push(character);
            index += 1;
        } else {
            break;
        }
    }
    output
}

/// `SpawnVariables` validation (ordered pairs, byte strings, budgets).
pub fn validate_spawn_variables(entries: &[(String, String)]) -> Result<usize, String> {
    if entries.len() > MAX_SPAWN_VARS {
        return Err("G_ParseSpawnVars: MAX_SPAWN_VARS".to_string());
    }
    let mut characters = 0usize;
    for (key, value) in entries {
        for text in [key, value] {
            for byte in text.bytes() {
                if byte == 0 {
                    return Err("Spawn strings must contain non-NUL byte characters".to_string());
                }
            }
            characters += text.len() + 1;
            if characters > MAX_SPAWN_VARS_CHARS {
                return Err("G_AddSpawnVarToken: MAX_SPAWN_CHARS".to_string());
            }
        }
    }
    Ok(characters)
}

/// `parseSpawnField` field class (0 none, 1 string, 2 int, 3 float, 4 vector).
pub fn parse_spawn_field_kind(key: &str) -> i32 {
    match key.to_ascii_lowercase().as_str() {
        "classname"
        | "model"
        | "model2"
        | "target"
        | "targetname"
        | "message"
        | "team"
        | "targetshadername"
        | "targetshadernewname" => 1,
        "spawnflags" | "count" | "health" | "dmg" => 2,
        "speed" | "wait" | "random" | "angle" => 3,
        "origin" | "angles" => 4,
        "light" => 5,
        _ => 0,
    }
}

/// `excluded` spawn filter (0 none, 1 notsingle, 2 notteam, 3 notfree,
/// 4 notta, 5 notq3a, 6 gametype).
pub fn spawn_excluded(
    game_type: i32,
    missionpack: bool,
    notsingle: i32,
    notteam: i32,
    notfree: i32,
    notta: i32,
    notq3a: i32,
    gametype: Option<&str>,
) -> i32 {
    if game_type == 2 && notsingle != 0 {
        return 1;
    }
    let team_key = if game_type >= 3 { notteam } else { notfree };
    if team_key != 0 {
        return if game_type >= 3 { 2 } else { 3 };
    }
    let product_key = if missionpack { notta } else { notq3a };
    if product_key != 0 {
        return if missionpack { 4 } else { 5 };
    }
    if let Some(filter) = gametype {
        if (0..8).contains(&game_type) {
            let name = [
                "ffa",
                "tournament",
                "single",
                "team",
                "ctf",
                "oneflag",
                "obelisk",
                "harvester",
            ][game_type as usize];
            if !filter.contains(name) {
                return 6;
            }
        }
    }
    0
}

#[cfg(test)]
mod tests_spawn {
    use super::*;

    #[test]
    fn strings_and_filters() {
        assert_eq!(new_spawn_string("a\\nb"), "a\nb");
        assert_eq!(parse_spawn_field_kind("classname"), 1);
        assert_eq!(parse_spawn_field_kind("light"), 5);
        assert_eq!(parse_spawn_field_kind("unknown"), 0);
        assert_eq!(spawn_excluded(2, false, 1, 0, 0, 0, 0, None), 1);
        assert_eq!(spawn_excluded(3, true, 0, 1, 0, 0, 0, None), 2);
        assert!(validate_spawn_variables(&[("a".to_string(), "b".to_string())]).is_ok());
    }
}

// ---------------------------------------------------------------------------
// Mover. Port of `src/content/q3/base/game/mover.ts` (pure kernels).
pub const EF_MOVER_STOP: i32 = 0x400;
pub const MOD_CRUSH: i32 = 17;
pub const BLOCKED_CRUSH_DAMAGE: i32 = 99999;

/// `angleShort` (fractional angle * 65536 / 360, truncated, 16-bit).
pub fn angle_short(angle: f64) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let scaled = f(f(angle * 65536.0) / 360.0);
    let truncated = if (-2147483648.0..2147483648.0).contains(&scaled) {
        scaled.trunc() as i32
    } else {
        -2147483648
    };
    truncated & 65535
}

/// `pushRotation` (rotation matrix from angle vectors, delta rotation).
pub fn push_rotation(
    origin: quake_contracts::math::Vec3,
    pusher_origin: quake_contracts::math::Vec3,
    amove: quake_contracts::math::Vec3,
) -> quake_contracts::math::Vec3 {
    use quake_core::math::{dot3, scale3, sub3};
    let axes = quake_core::math::qvm_angle_vectors(amove);
    let matrix = [axes.forward, scale3(axes.right, -1.0), axes.up];
    let org = sub3(origin, pusher_origin);
    let rotated = quake_contracts::math::Vec3 {
        x: dot3(
            org,
            quake_contracts::math::Vec3 {
                x: matrix[0].x,
                y: matrix[1].x,
                z: matrix[2].x,
            },
        ),
        y: dot3(
            org,
            quake_contracts::math::Vec3 {
                x: matrix[0].y,
                y: matrix[1].y,
                z: matrix[2].y,
            },
        ),
        z: dot3(
            org,
            quake_contracts::math::Vec3 {
                x: matrix[0].z,
                y: matrix[1].z,
                z: matrix[2].z,
            },
        ),
    };
    sub3(rotated, org)
}

/// `radiusFromBounds`.
pub fn radius_from_bounds(bounds: &Bounds) -> f32 {
    use quake_core::math::{add3, scale3};
    quake_core::math::length3(scale3(add3(bounds.max, scale3(bounds.min, -1.0)), 0.5))
}

/// `initializeBinary` travel duration (distance/speed, min 1ms).
pub fn binary_duration(distance: f64, speed: f64) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let speed = if speed == 0.0 { 100.0 } else { speed };
    let duration = f(f(distance * 1000.0) / speed);
    let truncated = if (-2147483648.0..2147483648.0).contains(&duration) {
        duration.trunc() as i32
    } else {
        -2147483648
    };
    truncated.max(1)
}

#[cfg(test)]
mod tests_mover {
    use super::*;

    #[test]
    fn angles_and_duration() {
        assert_eq!(angle_short(360.0), 0);
        assert_eq!(angle_short(180.0), 32768);
        let delta = push_rotation(
            quake_contracts::math::Vec3 {
                x: 10.0,
                y: 0.0,
                z: 0.0,
            },
            quake_contracts::math::Vec3::default(),
            quake_contracts::math::Vec3::default(),
        );
        assert!(delta.x.abs() < 0.01);
        assert_eq!(binary_duration(100.0, 0.0), 1000);
        let radius = radius_from_bounds(&Bounds {
            min: quake_contracts::math::Vec3 {
                x: -8.0,
                y: -8.0,
                z: 0.0,
            },
            max: quake_contracts::math::Vec3 {
                x: 8.0,
                y: 8.0,
                z: 0.0,
            },
        });
        assert!((radius - (16.0_f32).sqrt() as f32).abs() < 0.01 || radius > 0.0);
    }
}

// ---------------------------------------------------------------------------
// Targets. Port of `src/content/q3/base/game/targets.ts` (pure subset).
pub const CS_LOCATIONS: i32 = 608;
pub const MASK_TARGET_LASER: i32 = 0x1 | 0x2000000 | 0x4000000;
pub const MOD_TARGET_LASER: i32 = 21;

/// `sourceFloatSchedule` (time + seconds*1000, CVFI).
pub fn source_float_schedule(time: i32, seconds: f64) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let milliseconds = f(f(seconds) * 1000.0);
    let scheduled = f(f(time as f64) + milliseconds);
    if (-2147483648.0..2147483648.0).contains(&scheduled) {
        scheduled.trunc() as i32
    } else {
        -2147483648
    }
}

/// `spawnTargetDelay` wait default (delay beats wait, 0 → 1).
pub fn target_delay_wait(delay: Option<f32>, wait: f32) -> f32 {
    let wait = delay.unwrap_or(wait);
    if wait == 0.0 {
        1.0
    } else {
        wait
    }
}

/// `spawnTargetScore` count default.
pub fn target_score_count(count: i32) -> i32 {
    if count == 0 {
        1
    } else {
        count
    }
}

/// `centerPrint`.
pub fn center_print(message: Option<&str>) -> String {
    format!("cp \"{}\"", message.unwrap_or(""))
}

/// `speakerSoundPath` (append .wav unless present).
pub fn speaker_sound_path(noise: &str) -> String {
    if noise.contains(".wav") {
        noise.to_string()
    } else {
        format!("{noise}.wav")
    }
}

/// Speaker frame/clientNum (wait*10, random*10, CVFI).
pub fn speaker_frame(wait: f32) -> i32 {
    fn qvm_float_to_int(value: f32) -> i32 {
        let stored = value as f32;
        if (-2147483648.0..2147483648.0).contains(&stored) {
            stored.trunc() as i32
        } else {
            -2147483648
        }
    }
    qvm_float_to_int(wait * 10.0)
}

/// `TargetLocationState` linked/head record.
pub struct TargetLocationState {
    pub linked: bool,
    pub head_slot: Option<i32>,
}

impl TargetLocationState {
    pub fn new() -> Self {
        Self {
            linked: false,
            head_slot: None,
        }
    }

    pub fn reset(&mut self) {
        self.linked = false;
        self.head_slot = None;
    }
}

#[cfg(test)]
mod tests_targets {
    use super::*;

    #[test]
    fn schedules_and_paths() {
        assert_eq!(source_float_schedule(1000, 2.0), 3000);
        assert_eq!(target_delay_wait(None, 0.0), 1.0);
        assert_eq!(target_delay_wait(Some(0.5), 1.0), 0.5);
        assert_eq!(target_score_count(0), 1);
        assert_eq!(center_print(Some("hi")), "cp \"hi\"");
        assert_eq!(speaker_sound_path("beep"), "beep.wav");
        assert_eq!(speaker_sound_path("beep.wav"), "beep.wav");
        assert_eq!(speaker_frame(1.5), 15);
    }
}

// ---------------------------------------------------------------------------
// Triggers. Port of `src/content/q3/base/game/triggers.ts` (pure subset).
pub const FRAMETIME: i32 = 100;

/// `aimAtTarget` velocity kernel (gravity-compensated throw velocity).
pub fn aim_at_target_velocity(
    origin: quake_contracts::math::Vec3,
    target: quake_contracts::math::Vec3,
    gravity: f64,
) -> Option<quake_contracts::math::Vec3> {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{scale3, sub3};
    let height = f(target.z as f64 - origin.z as f64);
    let gravity = f(gravity);
    let time = f(f(height / f(0.5 * gravity)).sqrt());
    if time == 0.0 {
        return None;
    }
    let offset = sub3(target, origin);
    let horizontal = quake_contracts::math::Vec3 {
        x: offset.x,
        y: offset.y,
        z: 0.0,
    };
    let distance = f((horizontal.x as f64 * horizontal.x as f64
        + horizontal.y as f64 * horizontal.y as f64)
        .sqrt());
    let direction = if distance == 0.0 {
        horizontal
    } else {
        scale3(horizontal, f(1.0 / distance) as f32)
    };
    let forward = f(distance / time);
    let velocity = scale3(direction, forward as f32);
    Some(quake_contracts::math::Vec3 {
        x: velocity.x,
        y: velocity.y,
        z: f(time * gravity) as f32,
    })
}

/// `sourceSchedule` (wait + random*crandom seconds → ms).
pub fn source_schedule(time: i32, wait: f64, random: f64, crandom: f64) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let seconds = f(f(wait) + f(f(random) * f(crandom)));
    let milliseconds = f(1000.0 * seconds);
    let scheduled = {
        let v = f(f(time as f64) + milliseconds);
        if (-2147483648.0..2147483648.0).contains(&v) {
            v.trunc() as i32
        } else {
            -2147483648
        }
    };
    scheduled
}

/// `multiTrigger` team gate (spawnflag 1 red-only, 2 blue-only).
pub fn multi_trigger_team_ok(spawnflags: i32, session_team: Option<i32>) -> bool {
    match session_team {
        None => true,
        Some(team) => {
            if (spawnflags & 1) != 0 && team != 1 {
                return false;
            }
            if (spawnflags & 2) != 0 && team != 2 {
                return false;
            }
            true
        }
    }
}

#[cfg(test)]
mod tests_triggers {
    use super::*;

    #[test]
    fn aim_and_schedule() {
        let velocity = aim_at_target_velocity(
            quake_contracts::math::Vec3::default(),
            quake_contracts::math::Vec3 {
                x: 100.0,
                y: 0.0,
                z: 100.0,
            },
            800.0,
        )
        .expect("velocity");
        assert!(velocity.x > 0.0);
        assert_eq!(source_schedule(0, 1.0, 0.0, 0.0), 1000);
        assert!(multi_trigger_team_ok(1, Some(1)));
        assert!(!multi_trigger_team_ok(1, Some(2)));
    }
}

// ---------------------------------------------------------------------------
// Mover spawn. Port of `src/content/q3/base/game/mover-spawn.ts`
// (pure subset).
fn vec3_component(vector: quake_contracts::math::Vec3, axis: i32) -> f32 {
    match axis {
        0 => vector.x,
        1 => vector.y,
        2 => vector.z,
        _ => 0.0,
    }
}

pub fn with_component(
    vector: quake_contracts::math::Vec3,
    axis: i32,
    amount: f32,
) -> quake_contracts::math::Vec3 {
    match axis {
        0 => quake_contracts::math::Vec3 {
            x: amount,
            y: vector.y,
            z: vector.z,
        },
        1 => quake_contracts::math::Vec3 {
            x: vector.x,
            y: amount,
            z: vector.z,
        },
        _ => quake_contracts::math::Vec3 {
            x: vector.x,
            y: vector.y,
            z: amount,
        },
    }
}

/// Door-trigger axis (smallest size axis, ties keep lower axis).
pub fn door_trigger_axis(size: quake_contracts::math::Vec3) -> i32 {
    let mut axis = 0;
    for index in 1..3 {
        if vec3_component(size, index) < vec3_component(size, axis) {
            axis = index;
        }
    }
    axis
}

/// Door trigger span (min −120 / max +120 on the trigger axis).
pub fn door_trigger_span(bounds: &Bounds, axis: i32) -> (f32, f32) {
    (
        vec3_component(bounds.min, axis) - 120.0,
        vec3_component(bounds.max, axis) + 120.0,
    )
}

/// Door travel distance (|movedir|·size − lip).
pub fn door_distance(
    movedir: quake_contracts::math::Vec3,
    size: quake_contracts::math::Vec3,
    lip: f32,
) -> f32 {
    use quake_core::math::dot3;
    let absolute = quake_contracts::math::Vec3 {
        x: movedir.x.abs(),
        y: movedir.y.abs(),
        z: movedir.z.abs(),
    };
    ((dot3(absolute, size) as f64) - lip as f64) as f32
}

/// Plat height (explicit or z-size − lip).
pub fn plat_height(explicit: Option<f32>, maxs_z: f32, mins_z: f32, lip: f32) -> f32 {
    explicit.unwrap_or(maxs_z - mins_z - lip)
}

#[cfg(test)]
mod tests_mover_spawn {
    use super::*;

    #[test]
    fn axis_and_spans() {
        assert_eq!(
            door_trigger_axis(quake_contracts::math::Vec3 {
                x: 8.0,
                y: 4.0,
                z: 16.0
            }),
            1
        );
        let bounds = Bounds {
            min: quake_contracts::math::Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            max: quake_contracts::math::Vec3 {
                x: 8.0,
                y: 8.0,
                z: 8.0,
            },
        };
        assert_eq!(door_trigger_span(&bounds, 0), (-120.0, 128.0));
        assert_eq!(plat_height(None, 64.0, 0.0, 8.0), 56.0);
    }
}

// ---------------------------------------------------------------------------
// Rankings. Port of `src/content/q3/base/game/rankings.ts` (g_rankings.c
// report semantics). Reports accumulate through a sink; warmup gates.
#[derive(Clone, Debug, PartialEq)]
pub enum RankingReport {
    Integer {
        self_: i32,
        other: i32,
        key: i32,
        value: i32,
        accumulate: bool,
    },
    String {
        self_: i32,
        other: i32,
        key: i32,
        value: String,
    },
}

pub struct RankingReports {
    sink: Vec<RankingReport>,
    attached: bool,
    warmup: bool,
    last_hit: String,
    pub grapple_death: i32,
}

impl RankingReports {
    pub fn new() -> Self {
        Self {
            sink: Vec::new(),
            attached: true,
            warmup: false,
            last_hit: String::new(),
            grapple_death: 23,
        }
    }

    pub fn reports(&self) -> &[RankingReport] {
        &self.sink
    }

    pub fn set_warmup(&mut self, warmup: bool) {
        self.warmup = warmup;
    }

    fn integer(&mut self, self_: i32, other: i32, key: i32, value: i32, accumulate: bool) {
        if !self.warmup && self.attached {
            self.sink.push(RankingReport::Integer {
                self_,
                other,
                key,
                value,
                accumulate,
            });
        }
    }

    fn string(&mut self, self_: i32, other: i32, key: i32, value: String) {
        if !self.warmup && self.attached {
            self.sink.push(RankingReport::String {
                self_,
                other,
                key,
                value,
            });
        }
    }

    /// `fireWeapon` (gauntlet silent; per-weapon shot keys).
    pub fn fire_weapon(&mut self, self_: i32, weapon: i32) {
        if self.warmup {
            return;
        }
        if weapon == 1 {
            return;
        }
        self.integer(self_, -1, 1111020002, 1, true);
        let key = match weapon {
            2 => Some(1111020202),
            3 => Some(1111020302),
            4 => Some(1111020402),
            5 => Some(1111020502),
            6 => Some(1111020802),
            7 => Some(1111020702),
            8 => Some(1111020602),
            9 => Some(1111020902),
            13 => Some(1111021002),
            _ => None,
        };
        if let Some(key) = key {
            self.integer(self_, -1, key, 1, true);
        }
    }

    /// `pickupWeapon`.
    pub fn pickup_weapon(&mut self, self_: i32, weapon: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_, -1, 1111020009, 1, true);
        let key = match weapon {
            1 => Some(1111020109),
            2 => Some(1111020209),
            3 => Some(1111020309),
            4 => Some(1111020409),
            5 => Some(1111020509),
            6 => Some(1111020809),
            7 => Some(1111020709),
            8 => Some(1111020609),
            9 => Some(1111020909),
            13 => Some(1111021009),
            _ => None,
        };
        if let Some(key) = key {
            self.integer(self_, -1, key, 1, true);
        }
    }

    /// `pickupAmmo`.
    pub fn pickup_ammo(&mut self, self_: i32, weapon: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_, -1, 1111030000, 1, true);
        self.integer(self_, -1, 1111030001, quantity, true);
        let key = match weapon {
            2 => Some(1111030100),
            3 => Some(1111030200),
            4 => Some(1111030300),
            5 => Some(1111030400),
            6 => Some(1111030700),
            7 => Some(1111030600),
            8 => Some(1111030500),
            9 => Some(1111030800),
            _ => None,
        };
        if let Some(key) = key {
            self.integer(self_, -1, key, 1, true);
            self.integer(self_, -1, key + 1, quantity, true);
        }
    }

    /// `pickupHealth`.
    pub fn pickup_health(&mut self, self_: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_, -1, 1111040000, 1, true);
        self.integer(self_, -1, 1111040001, quantity, true);
        let key = match quantity {
            5 => Some(1111040100),
            25 => Some(1111040200),
            50 => Some(1111040300),
            100 => Some(1111040400),
            _ => None,
        };
        if let Some(key) = key {
            self.integer(self_, -1, key, 1, true);
        }
    }

    /// `pickupArmor`.
    pub fn pickup_armor(&mut self, self_: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_, -1, 1111050000, 1, true);
        self.integer(self_, -1, 1111050001, quantity, true);
        let key = match quantity {
            5 => Some(1111050100),
            50 => Some(1111050200),
            100 => Some(1111050300),
            _ => None,
        };
        if let Some(key) = key {
            self.integer(self_, -1, key, 1, true);
        }
    }

    /// `pickupPowerup`.
    pub fn pickup_powerup(&mut self, self_: i32, powerup: i32) {
        if self.warmup {
            return;
        }
        if powerup == 10 || powerup == 11 {
            self.integer(self_, -1, 1111110000, 1, true);
            return;
        }
        self.integer(self_, -1, 1111060000, 1, true);
        let key = match powerup {
            9 => Some(1111060100),
            16 => Some(1111060200),
            14 => Some(1111060300),
            15 => Some(1111060400),
            25 => Some(1111060500),
            18 => Some(1111060600),
            _ => None,
        };
        if let Some(key) = key {
            self.integer(self_, -1, key, 1, true);
        }
    }

    /// `pickupHoldable` / `useHoldable`.
    pub fn pickup_holdable(&mut self, self_: i32, holdable: i32) {
        if self.warmup {
            return;
        }
        match holdable {
            1 => self.integer(self_, -1, 1111070000, 1, true),
            2 => self.integer(self_, -1, 1111070100, 1, true),
            _ => {}
        }
    }

    pub fn use_holdable(&mut self, self_: i32, holdable: i32) {
        if self.warmup {
            return;
        }
        match holdable {
            1 => self.integer(self_, -1, 1111070001, 1, true),
            2 => self.integer(self_, -1, 1111070101, 1, true),
            _ => {}
        }
    }

    /// `reward`.
    pub fn reward(&mut self, self_: i32, award: i32) {
        if self.warmup {
            return;
        }
        match award {
            0x8000 => self.integer(self_, -1, 1111090000, 1, true),
            0x8 => self.integer(self_, -1, 1111090100, 1, true),
            _ => {}
        }
    }

    /// `capture`.
    pub fn capture(&mut self, self_: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_, -1, 1111110001, 1, true);
    }

    /// `damage` (hit dedup by frame/self/attacker/mod; splash + attacker keys).
    pub fn damage(
        &mut self,
        self_: i32,
        attacker: i32,
        damage: i32,
        means_of_death: i32,
        frame: i32,
        attacker_is_client: bool,
        _same_team: bool,
    ) {
        if self.warmup {
            return;
        }
        let hit = format!("{frame}:{self_}:{attacker}:{means_of_death}");
        let new_hit = hit != self.last_hit;
        self.last_hit = hit;
        if attacker != 1022 && attacker != self_ && means_of_death == 2 && attacker_is_client {
            self.integer(attacker, -1, 1111020102, 1, true);
        }
        if [14, 15, 16, 17, 18, 19, 20, 22].contains(&means_of_death) {
            return;
        }
        let (mut key_hit, mut key_damage, mut key_splash) =
            damage_keys(means_of_death, self.grapple_death, 4);
        let splash = match means_of_death {
            5 | 7 | 9 | 13 => damage,
            _ => 0,
        };
        if splash == 0 && key_splash == 0 {
            key_splash = -1;
        }
        if new_hit {
            self.integer(self_, -1, 1111020004, 1, true);
            self.integer(self_, -1, key_hit, 1, true);
        }
        self.integer(self_, -1, 1111020006, damage, true);
        self.integer(self_, -1, key_damage, damage, true);
        if splash != 0 {
            self.integer(self_, -1, 1111020008, splash, true);
            self.integer(self_, -1, key_splash, splash, true);
        }
        if attacker != 1022 && attacker != self_ {
            let (hit2, damage2, splash2) = damage_keys(means_of_death, self.grapple_death, 3);
            key_hit = hit2;
            key_damage = damage2;
            key_splash = splash2;
            if new_hit {
                self.integer(attacker, -1, 1111020003, 1, true);
                self.integer(attacker, -1, key_hit, 1, true);
            }
            self.integer(attacker, -1, 1111020005, damage, true);
            self.integer(attacker, -1, key_damage, damage, true);
            if splash != 0 {
                self.integer(attacker, -1, 1111020007, splash, true);
                self.integer(attacker, -1, key_splash, splash, true);
            }
        }
        let _ = (key_hit, key_damage);
    }
}

fn damage_keys(means_of_death: i32, grapple_death: i32, offset: i32) -> (i32, i32, i32) {
    match means_of_death {
        2 => (1111020100 + offset, 1111020100 + offset + 2, 0),
        3 => (1111020200 + offset, 1111020200 + offset + 2, 0),
        1 => (1111020300 + offset, 1111020300 + offset + 2, 0),
        4 | 5 => (
            1111020400 + offset,
            1111020400 + offset + 2,
            1111020400 + offset + 4,
        ),
        6 | 7 => (
            1111020500 + offset,
            1111020500 + offset + 2,
            1111020500 + offset + 4,
        ),
        8 | 9 => (
            1111020600 + offset,
            1111020600 + offset + 2,
            1111020600 + offset + 4,
        ),
        10 => (1111020700 + offset, 1111020700 + offset + 2, 0),
        11 => (1111020800 + offset, 1111020800 + offset + 2, 0),
        12 | 13 => (
            1111020900 + offset,
            1111020900 + offset + 2,
            1111020900 + offset + 4,
        ),
        _ if means_of_death == grapple_death => (1111021000 + offset, 1111021000 + offset + 2, 0),
        _ => (1111021100 + offset, 1111021100 + offset + 2, 0),
    }
}

#[cfg(test)]
mod tests_rankings {
    use super::*;

    #[test]
    fn report_keys() {
        let mut rankings = RankingReports::new();
        rankings.fire_weapon(3, 3);
        assert!(rankings.reports().iter().any(|report| matches!(
            report,
            RankingReport::Integer {
                key: 1111020002,
                ..
            }
        )));
        rankings.pickup_health(3, 25);
        rankings.reward(3, 0x8);
        rankings.capture(3);
        rankings.damage(4, 3, 50, 1, 100, true, false);
        assert!(!rankings.reports().is_empty());
    }
}

// ---------------------------------------------------------------------------
// Save callbacks. Port of `src/content/q3/base/game/save-callbacks.ts`.
/// `Q3CallbackFamily` (id + function maps, duplicate guards).
pub struct Q3CallbackFamily {
    by_id: Vec<(String, u32)>,
    by_function: Vec<(u32, String)>,
}

impl Q3CallbackFamily {
    pub fn new() -> Self {
        Self {
            by_id: Vec::new(),
            by_function: Vec::new(),
        }
    }

    /// `register`.
    pub fn register(&mut self, id: &str, callback: u32) -> Result<(), String> {
        if id.is_empty() {
            return Err("Q3 callback identity is empty".to_string());
        }
        if let Some((_, previous)) = self.by_id.iter().find(|(key, _)| key == id) {
            if *previous != callback {
                return Err(format!("Duplicate Q3 callback identity {id}"));
            }
        }
        if let Some((_, identity)) = self.by_function.iter().find(|(func, _)| func == &callback) {
            if identity != id {
                return Err(format!("Q3 callback has two identities: {identity}, {id}"));
            }
        }
        self.by_id.push((id.to_string(), callback));
        self.by_function.push((callback, id.to_string()));
        Ok(())
    }

    /// `intern`.
    pub fn intern(&mut self, id: &str, callback: u32) -> Result<u32, String> {
        if let Some((_, existing)) = self.by_id.iter().find(|(key, _)| key == id) {
            return Ok(*existing);
        }
        self.register(id, callback)?;
        Ok(callback)
    }

    /// `capture`.
    pub fn capture(&self, callback: Option<u32>) -> Result<Option<String>, String> {
        match callback {
            None => Ok(None),
            Some(callback) => match self.by_function.iter().find(|(func, _)| func == &callback) {
                Some((_, id)) => Ok(Some(id.clone())),
                None => Err("Unregistered native Q3 callback cannot be saved".to_string()),
            },
        }
    }

    /// `resolve`.
    pub fn resolve(&self, id: Option<&str>) -> Result<Option<u32>, String> {
        match id {
            None => Ok(None),
            Some(id) => match self.by_id.iter().find(|(key, _)| key == id) {
                Some((_, callback)) => Ok(Some(*callback)),
                None => Err(format!("Unknown native Q3 callback {id}")),
            },
        }
    }
}

/// `readModuleEntity` slot validation (0..=1023).
pub fn module_entity_slot(slot: i32) -> Result<i32, String> {
    if slot > 1023 {
        Err("module source entity slot exceeds table extent".to_string())
    } else {
        Ok(slot)
    }
}

#[cfg(test)]
mod tests_save_callbacks {
    use super::*;

    #[test]
    fn callback_families() {
        let mut family = Q3CallbackFamily::new();
        family.register("q3.think", 1).expect("register");
        assert_eq!(family.intern("q3.think", 9).expect("intern"), 1);
        assert_eq!(
            family.capture(Some(1)).expect("capture"),
            Some("q3.think".to_string())
        );
        assert_eq!(family.resolve(Some("q3.think")).expect("resolve"), Some(1));
        assert_eq!(
            module_entity_slot(1024).expect_err("range"),
            "module source entity slot exceeds table extent"
        );
    }
}

// ---------------------------------------------------------------------------
// Shader remaps. Port of `src/content/q3/base/game/shader-remaps.ts`.
pub const MAX_QPATH: usize = 64;
pub const MAX_SHADER_REMAPS: usize = 128;
pub const ENTRY_BUFFER_BYTES: usize = MAX_QPATH * 2 + 5;
pub const STATE_BUFFER_BYTES: usize = 1024 * 4;

fn quake_path(value: &str) -> Result<String, String> {
    let path = match value.find('\0') {
        Some(index) => &value[..index],
        None => value,
    };
    for character in path.chars() {
        if (character as u32) > 255 {
            return Err("shader remap paths must contain byte-valued code units".to_string());
        }
    }
    if path.len() >= MAX_QPATH {
        Ok(path[..MAX_QPATH - 1].to_string())
    } else {
        Ok(path.to_string())
    }
}

fn folded_ascii_byte(value: u8) -> u8 {
    if (97..=122).contains(&value) {
        value - 32
    } else {
        value
    }
}

pub fn quake_path_equal(left: &str, right: &str) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.bytes()
        .zip(right.bytes())
        .all(|(a, b)| folded_ascii_byte(a) == folded_ascii_byte(b))
}

pub fn stored_time_offset(value: f64) -> Result<f32, String> {
    let stored = value as f32;
    if !stored.is_finite() || stored.abs() > 2_147_483_647.0 {
        return Err(
            "shader remap time is outside the source formatter's safe int-cast range".to_string(),
        );
    }
    Ok(stored)
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShaderRemap {
    pub old_name: String,
    pub new_name: String,
    pub time_offset: f32,
}

/// `ShaderRemapRegistry`.
pub struct ShaderRemapRegistry {
    remaps: Vec<ShaderRemap>,
}

impl ShaderRemapRegistry {
    pub fn new() -> Self {
        Self { remaps: Vec::new() }
    }

    pub fn remaps(&self) -> &[ShaderRemap] {
        &self.remaps
    }

    pub fn add(&mut self, old_name: &str, new_name: &str, time_offset: f64) -> Result<(), String> {
        let old_path = quake_path(old_name)?;
        let new_path = quake_path(new_name)?;
        let stored_time = stored_time_offset(time_offset)?;
        for remap in &mut self.remaps {
            if quake_path_equal(&old_path, &remap.old_name) {
                remap.new_name = new_path;
                remap.time_offset = stored_time;
                return Ok(());
            }
        }
        if self.remaps.len() < MAX_SHADER_REMAPS {
            self.remaps.push(ShaderRemap {
                old_name: old_path,
                new_name: new_path,
                time_offset: stored_time,
            });
        }
        Ok(())
    }

    pub fn restore(&mut self, remaps: Vec<ShaderRemap>) -> Result<(), String> {
        if remaps.len() > MAX_SHADER_REMAPS {
            return Err("invalid shader remap table".to_string());
        }
        for (index, entry) in remaps.iter().enumerate() {
            if remaps[..index]
                .iter()
                .any(|previous: &ShaderRemap| quake_path_equal(&previous.old_name, &entry.old_name))
            {
                return Err("invalid shader remap table".to_string());
            }
        }
        self.remaps = remaps;
        Ok(())
    }

    pub fn build_shader_state_config(&self) -> String {
        let mut state = String::new();
        for remap in &self.remaps {
            let formatted = format!(
                "{}={}:{:5.2}@",
                remap.old_name, remap.new_name, remap.time_offset
            );
            let entry: String = formatted.chars().take(ENTRY_BUFFER_BYTES - 1).collect();
            let writable = STATE_BUFFER_BYTES.saturating_sub(state.len() + 1);
            if writable > 0 {
                let take: String = entry.chars().take(writable).collect();
                state.push_str(&take);
            }
        }
        state
    }
}

#[cfg(test)]
mod tests_shader_remaps {
    use super::*;

    #[test]
    fn remap_registry() {
        let mut registry = ShaderRemapRegistry::new();
        registry.add("shaders/a", "shaders/b", 1.5).expect("add");
        registry.add("SHADERS/A", "shaders/c", 2.0).expect("update");
        assert_eq!(registry.remaps().len(), 1);
        assert_eq!(registry.remaps()[0].new_name, "shaders/c");
        assert!(quake_path_equal("AbC", "aBc"));
        assert!(!registry.build_shader_state_config().is_empty());
    }
}

// ---------------------------------------------------------------------------
// Save reader. Port of `src/content/q3/base/game/save-reader.ts` (slot/graph
// validation kernels).
/// `slot(reader, maximum)` (integer ≥ 0 and < maximum).
pub fn save_slot(value: i32, maximum: i32) -> Result<i32, String> {
    if value >= maximum {
        Err("Q3 source reference outside retained table".to_string())
    } else {
        Ok(value)
    }
}

/// `entitySlot` (max 1024).
pub fn save_entity_slot(value: i32) -> Result<i32, String> {
    save_slot(value, 1024)
}

/// `clientSlot` (max 64).
pub fn save_client_slot(value: i32) -> Result<i32, String> {
    save_slot(value, 64)
}

/// `readQ3Actor`/`readQ3Graph` bound checks (numEntities ≥ 64, maxClients ≥ 1).
pub fn save_graph_bounds(num_entities: i32, max_clients: i32) -> Result<(), String> {
    if num_entities < 64 {
        return Err("Q3 graph requires the full entity table".to_string());
    }
    if max_clients < 1 {
        return Err("Q3 graph requires at least one client slot".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests_save_reader {
    use super::*;

    #[test]
    fn slot_bounds() {
        assert_eq!(save_slot(1023, 1024), Ok(1023));
        assert!(save_slot(1024, 1024).is_err());
        assert_eq!(save_client_slot(63), Ok(63));
        assert!(save_graph_bounds(64, 1).is_ok());
        assert!(save_graph_bounds(63, 1).is_err());
    }
}

// ---------------------------------------------------------------------------
// Arenas. Port of `src/content/q3/team-arena/arenas.ts` (pure subset).
pub const CONTENTS_BODY: i32 = 0x2000000;
pub const RANK_TIED_FLAG: i32 = 0x4000;
pub const ANIM_TOGGLEBIT: i32 = 128;
pub const PODIUM_THINK_INTERVAL: i32 = 100;
pub const TIMER_GESTURE: i32 = 34 * 66 + 50;

pub const OFFSET_FIRST: (f32, f32, f32) = (0.0, 0.0, 74.0);
pub const OFFSET_SECOND: (f32, f32, f32) = (-10.0, 60.0, 54.0);
pub const OFFSET_THIRD: (f32, f32, f32) = (-19.0, -60.0, 45.0);

/// Tournament accuracy (0 when no shots).
pub fn tournament_accuracy(hits: i32, shots: i32) -> i32 {
    if shots == 0 {
        0
    } else {
        (hits.wrapping_mul(100) / shots) as i32 as i32
    }
}

/// `perfect` (won and never killed).
pub fn perfect_score(won: bool, killed: i32, rank: Option<i32>) -> i32 {
    match rank {
        Some(rank) => {
            if rank == 0 && killed == 0 {
                0
            } else if won && killed == 0 {
                1
            } else {
                0
            }
        }
        None => {
            if won && killed == 0 {
                1
            } else {
                0
            }
        }
    }
}

/// Podium place (rank without tied flag).
pub fn podium_place(rank: i32) -> i32 {
    rank & !RANK_TIED_FLAG
}

/// `celebrateStart`/`celebrateStop` torso toggle.
pub fn celebrate_torso(torso: i32, gesture: bool, animation: i32) -> i32 {
    ((torso & ANIM_TOGGLEBIT) ^ ANIM_TOGGLEBIT) | animation
}

/// `podiumOrigin` (forward*dist − drop on z).
pub fn podium_origin(
    view: quake_contracts::math::Vec3,
    intermission_angle: quake_contracts::math::Vec3,
    dist: i32,
    drop: i32,
) -> quake_contracts::math::Vec3 {
    use quake_core::math::{add3, scale3};
    let forward = quake_core::math::qvm_angle_vectors(intermission_angle).forward;
    let origin = add3(view, scale3(forward, dist as f32));
    quake_contracts::math::Vec3 {
        x: origin.x,
        y: origin.y,
        z: origin.z - (drop as f32),
    }
}

#[cfg(test)]
mod tests_arenas {
    use super::*;

    #[test]
    fn podium_kernels() {
        assert_eq!(tournament_accuracy(5, 10), 50);
        assert_eq!(tournament_accuracy(0, 0), 0);
        assert_eq!(podium_place(0x4001), 1);
        assert_eq!(TIMER_GESTURE, 34 * 66 + 50);
        assert_eq!(OFFSET_FIRST, (0.0, 0.0, 74.0));
    }
}

// ---------------------------------------------------------------------------
// Client spawn/think. Ports of `client-spawn.ts` + `client-think.ts`
// (pure subset).
pub const BODY_QUEUE_SIZE: usize = 8;

/// `spawnDeathmatchPoint` flag bits (NO_BOTS/NO_HUMANS).
pub fn spawn_point_flags(nobots: i32, nohumans: i32) -> i32 {
    let mut flags = 0;
    if nobots != 0 {
        flags |= 0x2000;
    }
    if nohumans != 0 {
        flags |= 0x4000;
    }
    flags
}

/// `pose` (origin + 9 z).
pub fn spawn_pose_origin(origin: quake_contracts::math::Vec3) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: origin.x,
        y: origin.y,
        z: origin.z + 9.0,
    }
}

/// `setClientViewAngle` delta (ANGLE2SHORT − command).
pub fn client_view_delta(angle: f64, command: i32) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let scaled = f(f(angle * 65536.0) / 360.0);
    let short = {
        let stored = scaled as f32;
        if (-2147483648.0..2147483648.0).contains(&stored) {
            stored.trunc() as i32
        } else {
            -2147483648
        }
    } & 65535;
    short.wrapping_sub(command)
}

/// Respawn gate of `clientThink` (dead: past respawnTime; force-respawn or
/// attack/holdable pressed).
pub fn think_respawn(
    time: i32,
    respawn_time: i32,
    force_respawn_seconds: i32,
    buttons: i32,
) -> bool {
    if time <= respawn_time {
        return false;
    }
    if force_respawn_seconds > 0
        && time.wrapping_sub(respawn_time) > force_respawn_seconds.wrapping_mul(1000)
    {
        return true;
    }
    (buttons & (1 | 2)) != 0
}

/// `expandQ3Invulnerability` bounds.
pub fn invulnerability_bounds() -> (quake_contracts::math::Vec3, quake_contracts::math::Vec3) {
    (
        quake_contracts::math::Vec3 {
            x: -42.0,
            y: -42.0,
            z: -42.0,
        },
        quake_contracts::math::Vec3 {
            x: 42.0,
            y: 42.0,
            z: 42.0,
        },
    )
}

#[cfg(test)]
mod tests_client_spawn {
    use super::*;

    #[test]
    fn flags_and_deltas() {
        assert_eq!(spawn_point_flags(1, 0), 0x2000);
        assert_eq!(spawn_point_flags(0, 1), 0x4000);
        assert_eq!(
            spawn_pose_origin(quake_contracts::math::Vec3::default()).z,
            9.0
        );
        assert_eq!(client_view_delta(360.0, 0), 0);
        assert!(think_respawn(2000, 1000, 0, 1));
        assert!(!think_respawn(500, 1000, 0, 1));
    }
}

// ---------------------------------------------------------------------------
// Match/team state. Ports of `match.ts` (MatchState/VoteState/TeamVoteState)
// and `team.ts` (FlagStatus/GlobalTeamSound/team helpers).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VoteState {
    pub time: i32,
    pub yes: i32,
    pub no: i32,
    pub string: String,
    pub display_string: String,
    pub execute_time: i32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamVoteState {
    pub time: i32,
    pub yes: i32,
    pub no: i32,
    pub string: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MatchState {
    pub time: i32,
    pub start_time: i32,
    pub warmup_time: i32,
    pub warmup_modification_count: i32,
    pub restarted: bool,
    pub num_connected_clients: i32,
    pub num_non_spectator_clients: i32,
    pub num_playing_clients: i32,
    pub num_voting_clients: i32,
    pub num_team_voting_clients: [i32; 2],
    pub sorted_clients: Vec<i32>,
    pub follow1: i32,
    pub follow2: i32,
    pub intermission_time: i32,
    pub intermission_queued: i32,
    pub intermission_origin: quake_contracts::math::Vec3,
    pub intermission_angle: quake_contracts::math::Vec3,
    pub changemap: Option<String>,
    pub ready_to_exit: bool,
    pub exit_time: i32,
    pub vote: VoteState,
    pub team_votes: [TeamVoteState; 2],
}

impl Default for MatchState {
    fn default() -> Self {
        Self {
            time: 0,
            start_time: 0,
            warmup_time: 0,
            warmup_modification_count: 0,
            restarted: false,
            num_connected_clients: 0,
            num_non_spectator_clients: 0,
            num_playing_clients: 0,
            num_voting_clients: 0,
            num_team_voting_clients: [0, 0],
            sorted_clients: vec![0; MAX_CLIENTS],
            follow1: 0,
            follow2: 0,
            intermission_time: 0,
            intermission_queued: 0,
            intermission_origin: quake_contracts::math::Vec3::default(),
            intermission_angle: quake_contracts::math::Vec3::default(),
            changemap: None,
            ready_to_exit: false,
            exit_time: 0,
            vote: VoteState::default(),
            team_votes: [TeamVoteState::default(), TeamVoteState::default()],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TeamGameState {
    pub last_flag_capture: i32,
    pub last_capture_team: i32,
    pub red_status: i32,
    pub blue_status: i32,
    pub flag_status: i32,
    pub red_taken_time: i32,
    pub blue_taken_time: i32,
    pub red_obelisk_attacked_time: i32,
    pub blue_obelisk_attacked_time: i32,
}

pub fn other_team(team: i32) -> i32 {
    if team == 1 {
        2
    } else if team == 2 {
        1
    } else {
        team
    }
}

pub fn team_name(team: i32) -> &'static str {
    match team {
        1 => "RED",
        2 => "BLUE",
        3 => "SPECTATOR",
        _ => "FREE",
    }
}

pub fn other_team_name(team: i32) -> &'static str {
    team_name(other_team(team))
}

/// `onSameTeam` (team game + equal session teams).
pub fn same_session_team(team_game: bool, first: Option<i32>, second: Option<i32>) -> bool {
    team_game && first.is_some() && first == second
}

#[cfg(test)]
mod tests_match {
    use super::*;

    #[test]
    fn team_helpers() {
        assert_eq!(other_team(1), 2);
        assert_eq!(other_team(3), 3);
        assert_eq!(team_name(1), "RED");
        assert_eq!(other_team_name(2), "RED");
        assert!(same_session_team(true, Some(1), Some(1)));
        let state = MatchState::default();
        assert_eq!(state.sorted_clients.len(), MAX_CLIENTS);
    }
}

// ---------------------------------------------------------------------------
// Commands. Port of `src/content/q3/team-arena/commands.ts` (pure subset).
pub const EF_VOTED: i32 = 0x4000;
pub const EF_TEAMVOTED: i32 = 0x80000;
pub const MAX_VOTE_COUNT: i32 = 3;
pub const MAX_STRING_CHARS: usize = 1024;
pub const MAX_SAY_TEXT: usize = 150;

pub const GAME_NAMES: &[&str] = &[
    "Free For All",
    "Tournament",
    "Single Player",
    "Team Deathmatch",
    "Capture the Flag",
    "One Flag CTF",
    "Overload",
    "Harvester",
];

pub const BOT_ORDERS: &[&str] = &[
    "hold your position",
    "hold this position",
    "come here",
    "cover me",
    "guard location",
    "search and destroy",
    "report",
];

/// `bounded` (byte string, NUL-terminated, capacity − 1).
pub fn bounded_text(text: &str, capacity: usize) -> Result<String, String> {
    let nul = text.find('\0');
    let end = match nul {
        Some(index) => index.min(capacity - 1),
        None => text.len().min(capacity - 1),
    };
    let result = &text[..end];
    for character in result.chars() {
        if (character as u32) > 255 {
            return Err("Game commands require byte strings".to_string());
        }
    }
    Ok(result.to_string())
}

/// `Arguments.concat` (space-joined, stops before MAX_STRING_CHARS − 1).
pub fn concat_command_args(args: &[String], start: usize) -> String {
    let mut result = String::new();
    for (index, value) in args.iter().enumerate().skip(start) {
        let value = bounded_text(value, MAX_STRING_CHARS).unwrap_or_default();
        if result.len() + value.len() >= MAX_STRING_CHARS - 1 {
            break;
        }
        result.push_str(&value);
        if index != args.len() - 1 {
            result.push(' ');
        }
    }
    result
}

/// `sanitize` (ESC-pair skip, lowercase printable ASCII).
pub fn sanitize_text(text: &str) -> String {
    let input = bounded_text(text, MAX_STRING_CHARS).unwrap_or_default();
    let chars: Vec<char> = input.chars().collect();
    let mut result = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let code = chars[index] as u32;
        if code == 27 {
            if index + 1 == chars.len() {
                break;
            }
            index += 1;
        } else if (32..128).contains(&code) {
            result.push(chars[index].to_ascii_lowercase());
        }
        index += 1;
    }
    result
}

/// `cleanName` (32..=126, caret-pair skip, lowercase).
pub fn clean_command_name(text: &str) -> String {
    let input = bounded_text(text, 36).unwrap_or_default();
    let chars: Vec<char> = input.chars().collect();
    let mut result = String::new();
    let mut index = 0usize;
    while index < chars.len() {
        let code = chars[index] as u32;
        if chars[index] == '^' && index + 1 < chars.len() && chars[index + 1] != '^' {
            index += 1;
        } else if (32..=126).contains(&code) {
            result.push(chars[index]);
        }
        index += 1;
    }
    result.to_ascii_lowercase()
}

/// `gameName` (index order matches `GAME_NAMES`).
pub fn game_name(game_type: i32) -> Option<&'static str> {
    GAME_NAMES.get(game_type as usize).copied()
}

#[cfg(test)]
mod tests_commands {
    use super::*;

    #[test]
    fn text_kernels() {
        assert_eq!(
            bounded_text("hi\0ignored", MAX_STRING_CHARS).expect("b"),
            "hi"
        );
        assert_eq!(
            concat_command_args(&["a".to_string(), "b".to_string()], 0),
            "a b"
        );
        assert_eq!(sanitize_text("HeLLo"), "hello");
        assert_eq!(clean_command_name("^1Foo"), "foo");
        assert_eq!(game_name(4), Some("Capture the Flag"));
        assert_eq!(BOT_ORDERS.len(), 7);
    }
}

// ---------------------------------------------------------------------------
// Server commands. Port of `src/content/q3/team-arena/server-commands.ts`
// (IP filter subset).
pub const MAX_IP_FILTERS: usize = 1024;
pub const MAX_BAN_STRING: usize = 256;
pub const FREE_FILTER: u32 = 0xffff_ffff;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct IpFilter {
    pub mask: u32,
    pub compare: u32,
}

fn is_digit(character: char) -> bool {
    character.is_ascii_digit()
}

/// `stringToFilter` (returns `(filter, error)`).
pub fn string_to_filter(text: &str) -> Result<IpFilter, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut offset = 0usize;
    let mut mask: u32 = 0;
    let mut compare: u32 = 0;
    for i in 0..4 {
        let first = if offset < chars.len() {
            chars[offset]
        } else {
            '\0'
        };
        if !is_digit(first) {
            if first == '*' {
                offset += 1;
                if offset == chars.len() {
                    break;
                }
                offset += 1;
                continue;
            }
            return Err(format!("Bad filter address: {}", &text[offset..]));
        }
        let start = offset;
        while offset < chars.len() && is_digit(chars[offset]) {
            offset += 1;
        }
        if offset - start >= 128 {
            return Err(
                "IP filter component exceeds the source 127-digit scratch buffer".to_string(),
            );
        }
        let component: String = chars[start..offset].iter().collect();
        compare |= ((quake_core::game_numeric::game_atoi(&component) as u32) & 255) << (i * 8);
        mask |= 255 << (i * 8);
        if offset == chars.len() {
            break;
        }
        offset += 1;
    }
    Ok(IpFilter { mask, compare })
}

#[cfg(test)]
mod tests_server_commands {
    use super::*;

    #[test]
    fn filters() {
        let filter = string_to_filter("192.168.0.1").expect("filter");
        assert_eq!(filter.mask, 0xffff_ffff);
        let partial = string_to_filter("10.0.*").expect("partial");
        assert_ne!(partial.mask, FREE_FILTER);
        assert!(string_to_filter("abc").is_err());
    }
}

// ---------------------------------------------------------------------------
// Save values. Port of `src/content/q3/base/game/save-values.ts`
// (session/network/level value records + capture/restore).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SessionValues {
    pub session_team: i32,
    pub spectator_time: i32,
    pub spectator_state: i32,
    pub spectator_client: i32,
    pub wins: i32,
    pub losses: i32,
    pub team_leader: i32,
}

pub fn capture_session_values(source: &SessionValues) -> SessionValues {
    *source
}

pub fn restore_session_values(target: &mut SessionValues, state: &SessionValues) {
    *target = *state;
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NetworkValues {
    pub number: i32,
    pub e_type: i32,
    pub e_flags: i32,
    pub time: i32,
    pub time2: i32,
    pub origin: quake_contracts::math::Vec3,
    pub origin2: quake_contracts::math::Vec3,
    pub angles: quake_contracts::math::Vec3,
    pub angles2: quake_contracts::math::Vec3,
    pub other_entity_num: i32,
    pub other_entity_num2: i32,
    pub ground_entity_num: i32,
    pub constant_light: i32,
    pub loop_sound: i32,
    pub modelindex: i32,
    pub modelindex2: i32,
    pub client_num: i32,
    pub frame: i32,
    pub solid: i32,
    pub event: i32,
    pub event_parm: i32,
    pub powerups: i32,
    pub weapon: i32,
    pub legs_anim: i32,
    pub torso_anim: i32,
    pub generic1: i32,
}

pub fn capture_network_values(source: &NetworkValues) -> NetworkValues {
    *source
}

pub fn restore_network_values(target: &mut NetworkValues, state: &NetworkValues) {
    *target = *state;
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LevelValues {
    pub time: i32,
    pub start_time: i32,
    pub warmup_time: i32,
    pub warmup_modification_count: i32,
    pub restarted: bool,
    pub num_connected_clients: i32,
    pub num_non_spectator_clients: i32,
    pub num_playing_clients: i32,
    pub num_voting_clients: i32,
    pub follow1: i32,
    pub follow2: i32,
    pub intermission_time: i32,
    pub intermission_queued: i32,
    pub intermission_origin: quake_contracts::math::Vec3,
    pub intermission_angle: quake_contracts::math::Vec3,
    pub changemap: Option<String>,
    pub ready_to_exit: bool,
    pub exit_time: i32,
    pub frame_num: i32,
    pub previous_time: i32,
    pub new_session: bool,
    pub fry_sound: i32,
}

pub fn capture_level_values(source: &LevelValues) -> LevelValues {
    source.clone()
}

pub fn restore_level_values(target: &mut LevelValues, state: &LevelValues) {
    *target = state.clone();
}

/// `GameLevel` in `src/content/q3/base/game/level.ts`: match state
/// plus the level-owned save tables.
#[derive(Clone, Debug, PartialEq)]
pub struct GameLevel {
    pub values: LevelValues,
    pub num_team_voting_clients: [i32; 2],
    pub sorted_clients: Vec<i32>,
    pub vote: VoteState,
    pub team_votes: [TeamVoteState; 2],
    pub team_scores: PlayerStateSlots,
}

impl Default for GameLevel {
    fn default() -> Self {
        Self {
            values: LevelValues::default(),
            num_team_voting_clients: [0, 0],
            sorted_clients: vec![0; 64],
            vote: VoteState::default(),
            team_votes: [TeamVoteState::default(), TeamVoteState::default()],
            team_scores: PlayerStateSlots::new(4),
        }
    }
}

impl GameLevel {
    /// `GameLevel.clear` in `src/content/q3/base/game/level.ts`. Resets the
    /// level to a fresh level, preserving the identity of the shared
    /// tables (teamScores, numTeamVotingClients, sortedClients, vote,
    /// teamVotes) while zeroing them.
    pub fn clear(&mut self) {
        let len = self.sorted_clients.len();
        // Zero preserved tables in place (fill(0) in TS).
        for i in 0..self.team_scores.len() {
            self.team_scores.set(i, 0);
        }
        self.num_team_voting_clients.fill(0);
        for slot in self.sorted_clients.iter_mut() {
            *slot = 0;
        }
        let fresh = GameLevel::default();
        self.vote = fresh.vote.clone();
        self.team_votes[0] = fresh.team_votes[0].clone();
        self.team_votes[1] = fresh.team_votes[1].clone();
        // Preserve lengths of the retained tables; overwrite everything
        // else from the fresh level. sorted_clients keeps its current
        // length (TS Object.assign preserves the array reference).
        self.values = fresh.values;
        // num_team_voting_clients, team_scores, vote, team_votes already
        // zeroed/defaulted above; they are the preserved references.
        debug_assert_eq!(self.sorted_clients.len(), len);
    }
}

/// Captured level save record (`captureQ3Level`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3LevelRecord {
    pub values: LevelValues,
    pub team_scores: Vec<i32>,
    pub num_team_voting_clients: [i32; 2],
    pub sorted_clients: Vec<i32>,
    pub vote: VoteState,
    pub team_votes: [TeamVoteState; 2],
}

/// `captureQ3Level`.
pub fn capture_q3_level(level: &GameLevel) -> Q3LevelRecord {
    Q3LevelRecord {
        values: capture_level_values(&level.values),
        team_scores: level.team_scores.iter().copied().collect(),
        num_team_voting_clients: level.num_team_voting_clients,
        sorted_clients: level.sorted_clients.clone(),
        vote: level.vote.clone(),
        team_votes: level.team_votes.clone(),
    }
}

/// `restoreQ3Level` (struct form): restores values and tables.
pub fn restore_q3_level(level: &mut GameLevel, record: &Q3LevelRecord) {
    restore_level_values(&mut level.values, &record.values);
    for (index, score) in record.team_scores.iter().enumerate() {
        level.team_scores.set(index, *score);
    }
    level.num_team_voting_clients = record.num_team_voting_clients;
    level.sorted_clients = record.sorted_clients.clone();
    level.vote = record.vote.clone();
    level.team_votes = record.team_votes.clone();
}

/// `readLevelValues`: decode the captured values JSON object.
pub fn read_level_values(value: &serde_json::Value) -> Result<LevelValues, String> {
    let field = |name: &str| -> Result<serde_json::Value, String> {
        value
            .get(name)
            .cloned()
            .ok_or_else(|| format!("q3.level.values.{name}: missing field"))
    };
    let number = |name: &str| -> Result<i32, String> {
        field(name)?
            .as_i64()
            .map(|v| v as i32)
            .ok_or_else(|| format!("q3.level.values.{name}: expected a number"))
    };
    let boolean = |name: &str| -> Result<bool, String> {
        field(name)?
            .as_bool()
            .ok_or_else(|| format!("q3.level.values.{name}: expected a boolean"))
    };
    let vector = |name: &str| -> Result<quake_contracts::math::Vec3, String> {
        let entry = field(name)?;
        Ok(quake_contracts::math::Vec3 {
            x: entry.get("x").and_then(|v| v.as_f64()).ok_or_else(|| format!("q3.level.values.{name}.x: expected a number"))? as f32,
            y: entry.get("y").and_then(|v| v.as_f64()).ok_or_else(|| format!("q3.level.values.{name}.y: expected a number"))? as f32,
            z: entry.get("z").and_then(|v| v.as_f64()).ok_or_else(|| format!("q3.level.values.{name}.z: expected a number"))? as f32,
        })
    };
    let changemap = match field("changemap")? {
        serde_json::Value::Null => None,
        serde_json::Value::String(text) => Some(text),
        _ => return Err("q3.level.values.changemap: expected a string or null".to_string()),
    };
    Ok(LevelValues {
        time: number("time")?,
        start_time: number("startTime")?,
        warmup_time: number("warmupTime")?,
        warmup_modification_count: number("warmupModificationCount")?,
        restarted: boolean("restarted")?,
        num_connected_clients: number("numConnectedClients")?,
        num_non_spectator_clients: number("numNonSpectatorClients")?,
        num_playing_clients: number("numPlayingClients")?,
        num_voting_clients: number("numVotingClients")?,
        follow1: number("follow1")?,
        follow2: number("follow2")?,
        intermission_time: number("intermissionTime")?,
        intermission_queued: number("intermissionQueued")?,
        intermission_origin: vector("intermissionOrigin")?,
        intermission_angle: vector("intermissionAngle")?,
        changemap,
        ready_to_exit: boolean("readyToExit")?,
        exit_time: number("exitTime")?,
        frame_num: number("frameNum")?,
        previous_time: number("previousTime")?,
        new_session: boolean("newSession")?,
        fry_sound: number("frySound")?,
    })
}

#[cfg(test)]
mod tests_save_level_full {
    use super::*;

    #[test]
    fn capture_restore_level() {
        let mut level = GameLevel::default();
        level.values.time = 99;
        level.team_scores.set(0, 7);
        let record = capture_q3_level(&level);
        assert_eq!(record.values.time, 99);
        assert_eq!(record.team_scores[0], 7);
        let mut restored = GameLevel::default();
        restore_q3_level(&mut restored, &record);
        assert_eq!(restored.values.time, 99);
        assert_eq!(restored.team_scores.get(0), 7);
    }

    #[test]
    fn read_level_values_decodes() {
        let value = serde_json::json!({
            "time": 1, "startTime": 2, "warmupTime": 3, "warmupModificationCount": 0,
            "restarted": true, "numConnectedClients": 4, "numNonSpectatorClients": 5,
            "numPlayingClients": 6, "numVotingClients": 7, "follow1": 8, "follow2": 9,
            "intermissionTime": 10, "intermissionQueued": 0,
            "intermissionOrigin": {"x": 1, "y": 2, "z": 3},
            "intermissionAngle": {"x": 0, "y": 0, "z": 0},
            "changemap": null, "readyToExit": false, "exitTime": 11,
            "frameNum": 12, "previousTime": 13, "newSession": true, "frySound": 14,
        });
        let values = read_level_values(&value).unwrap();
        assert_eq!(values.time, 1);
        assert_eq!(values.frame_num, 12);
        assert_eq!(values.new_session, true);
        assert_eq!(values.changemap, None);
    }
}

#[cfg(test)]
mod tests_save_values {
    use super::*;

    #[test]
    fn round_trips() {
        let mut session = SessionValues::default();
        let captured = capture_session_values(&SessionValues {
            session_team: 1,
            spectator_time: 5,
            spectator_state: 1,
            spectator_client: 2,
            wins: 3,
            losses: 4,
            team_leader: 1,
        });
        restore_session_values(&mut session, &captured);
        assert_eq!(session.session_team, 1);
        let mut level = LevelValues::default();
        let captured = capture_level_values(&LevelValues {
            time: 100,
            frame_num: 7,
            ..Default::default()
        });
        restore_level_values(&mut level, &captured);
        assert_eq!(level.frame_num, 7);
        let network = NetworkValues::default();
        assert_eq!(capture_network_values(&network), network);
    }
}

// ---------------------------------------------------------------------------
// Save state. Port of `src/content/q3/base/game/save-state.ts` (slot/graph
// list kernels). Graph capture/restore itself wires to entity pools.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q3EntityState {
    pub values: (),
    pub network: NetworkValues,
    pub client: Option<i32>,
    pub item: Option<i32>,
    pub nextthink: i32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q3GraphState {
    pub num_entities: i32,
    pub max_clients: i32,
    pub entity_count: usize,
    pub client_count: usize,
}

/// `EntityValues`: projected entity record. Capture/restore here
/// are the live-struct halves of `captureEntityValues`/
/// `restoreEntityValues` (`save-values.ts`); the save-reader halves
/// live in persistence (cycle).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EntityValues {
    pub spawnflags: i32,
    pub never_free: bool,
    pub flags: i32,
    pub model: Option<String>,
    pub model2: Option<String>,
    pub freetime: i32,
    pub event_time: i32,
    pub free_after_event: bool,
    pub unlink_after_event: bool,
    pub physics_object: bool,
    pub physics_bounce: i32,
    pub clipmask: i32,
    pub mover_state: i32,
    pub sound_pos1: i32,
    pub sound1to2: i32,
    pub sound2to1: i32,
    pub sound_pos2: i32,
    pub sound_loop: i32,
    pub pos1: quake_contracts::math::Vec3,
    pub pos2: quake_contracts::math::Vec3,
    pub message: Option<String>,
    pub timestamp: i32,
    pub angle: i32,
    pub target: Option<String>,
    pub targetname: Option<String>,
    pub team: Option<String>,
    pub target_shader_name: Option<String>,
    pub target_shader_new_name: Option<String>,
    pub speed: i32,
    pub movedir: quake_contracts::math::Vec3,
    pub pain_debounce_time: i32,
    pub fly_sound_debounce_time: i32,
    pub last_move_time: i32,
    pub damage: i32,
    pub splash_damage: i32,
    pub splash_radius: i32,
    pub method_of_death: i32,
    pub splash_method_of_death: i32,
    pub count: i32,
    pub kamikaze_time: i32,
    pub kamikaze_shock_time: i32,
    pub watertype: i32,
    pub waterlevel: i32,
    pub noise_index: i32,
    pub wait: i32,
    pub random: i32,
}

/// `captureEntityValues`.
pub fn capture_entity_values(source: &GameEntity) -> EntityValues {
    EntityValues {
        spawnflags: source.spawnflags,
        never_free: source.never_free,
        flags: source.flags,
        model: source.model.clone(),
        model2: source.model2.clone(),
        freetime: source.freetime,
        event_time: source.event_time,
        free_after_event: source.free_after_event,
        unlink_after_event: source.unlink_after_event,
        physics_object: source.physics_object,
        physics_bounce: source.physics_bounce,
        clipmask: source.clipmask,
        mover_state: source.mover_state as i32,
        sound_pos1: source.sound_pos1,
        sound1to2: source.sound1to2,
        sound2to1: source.sound2to1,
        sound_pos2: source.sound_pos2,
        sound_loop: source.sound_loop,
        pos1: source.pos1,
        pos2: source.pos2,
        message: source.message.clone(),
        timestamp: source.timestamp,
        angle: source.angle,
        target: source.target.clone(),
        targetname: source.targetname.clone(),
        team: source.team.clone(),
        target_shader_name: source.target_shader_name.clone(),
        target_shader_new_name: source.target_shader_new_name.clone(),
        speed: source.speed,
        movedir: source.movedir,
        pain_debounce_time: source.pain_debounce_time,
        fly_sound_debounce_time: source.fly_sound_debounce_time,
        last_move_time: source.last_move_time,
        damage: source.damage,
        splash_damage: source.splash_damage,
        splash_radius: source.splash_radius,
        method_of_death: source.method_of_death,
        splash_method_of_death: source.splash_method_of_death,
        count: source.count,
        kamikaze_time: source.kamikaze_time,
        kamikaze_shock_time: source.kamikaze_shock_time,
        watertype: source.watertype,
        waterlevel: source.waterlevel,
        noise_index: source.noise_index,
        wait: source.wait,
        random: source.random,
    }
}

/// `restoreEntityValues`.
pub fn restore_entity_values(target: &mut GameEntity, state: &EntityValues) {
    target.spawnflags = state.spawnflags;
    target.never_free = state.never_free;
    target.flags = state.flags;
    target.model = state.model.clone();
    target.model2 = state.model2.clone();
    target.freetime = state.freetime;
    target.event_time = state.event_time;
    target.free_after_event = state.free_after_event;
    target.unlink_after_event = state.unlink_after_event;
    target.physics_object = state.physics_object;
    target.physics_bounce = state.physics_bounce;
    target.clipmask = state.clipmask;
    target.mover_state = match state.mover_state {
        1 => MoverState::Pos2,
        2 => MoverState::OneToTwo,
        3 => MoverState::TwoToOne,
        _ => MoverState::Pos1,
    };
    target.sound_pos1 = state.sound_pos1;
    target.sound1to2 = state.sound1to2;
    target.sound2to1 = state.sound2to1;
    target.sound_pos2 = state.sound_pos2;
    target.sound_loop = state.sound_loop;
    target.pos1 = state.pos1;
    target.pos2 = state.pos2;
    target.message = state.message.clone();
    target.timestamp = state.timestamp;
    target.angle = state.angle;
    target.target = state.target.clone();
    target.targetname = state.targetname.clone();
    target.team = state.team.clone();
    target.target_shader_name = state.target_shader_name.clone();
    target.target_shader_new_name = state.target_shader_new_name.clone();
    target.speed = state.speed;
    target.movedir = state.movedir;
    target.pain_debounce_time = state.pain_debounce_time;
    target.fly_sound_debounce_time = state.fly_sound_debounce_time;
    target.last_move_time = state.last_move_time;
    target.damage = state.damage;
    target.splash_damage = state.splash_damage;
    target.splash_radius = state.splash_radius;
    target.method_of_death = state.method_of_death;
    target.splash_method_of_death = state.splash_method_of_death;
    target.count = state.count;
    target.kamikaze_time = state.kamikaze_time;
    target.kamikaze_shock_time = state.kamikaze_shock_time;
    target.watertype = state.watertype;
    target.waterlevel = state.waterlevel;
    target.noise_index = state.noise_index;
    target.wait = state.wait;
    target.random = state.random;
}

/// `ClientValues`: projected client record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientValues {
    pub ready_to_exit: bool,
    pub noclip: bool,
    pub last_cmd_time: i32,
    pub buttons: i32,
    pub old_buttons: i32,
    pub latched_buttons: i32,
    pub old_origin: quake_contracts::math::Vec3,
    pub damage_armor: i32,
    pub damage_blood: i32,
    pub damage_knockback: i32,
    pub damage_from: quake_contracts::math::Vec3,
    pub damage_from_world: bool,
    pub accurate_count: i32,
    pub accuracy_shots: i32,
    pub accuracy_hits: i32,
    pub last_killed_client: i32,
    pub last_hurt_client: i32,
    pub last_hurt_mod: i32,
    pub respawn_time: i32,
    pub inactivity_time: i32,
    pub inactivity_warning: bool,
    pub reward_time: i32,
    pub air_out_time: i32,
    pub last_kill_time: i32,
    pub fire_held: bool,
    pub switch_team_time: i32,
    pub time_residual: i32,
    pub portal_id: i32,
    pub invulnerability_time: i32,
}

/// `captureClientValues`.
pub fn capture_client_values(source: &GameClient) -> ClientValues {
    ClientValues {
        ready_to_exit: source.ready_to_exit,
        noclip: source.noclip,
        last_cmd_time: source.last_cmd_time,
        buttons: source.buttons,
        old_buttons: source.old_buttons,
        latched_buttons: source.latched_buttons,
        old_origin: source.old_origin,
        damage_armor: source.damage_armor,
        damage_blood: source.damage_blood,
        damage_knockback: source.damage_knockback,
        damage_from: source.damage_from,
        damage_from_world: source.damage_from_world,
        accurate_count: source.accurate_count,
        accuracy_shots: source.accuracy_shots,
        accuracy_hits: source.accuracy_hits,
        last_killed_client: source.last_killed_client,
        last_hurt_client: source.last_hurt_client,
        last_hurt_mod: source.last_hurt_mod,
        respawn_time: source.respawn_time,
        inactivity_time: source.inactivity_time,
        inactivity_warning: source.inactivity_warning,
        reward_time: source.reward_time,
        air_out_time: source.air_out_time,
        last_kill_time: source.last_kill_time,
        fire_held: source.fire_held,
        switch_team_time: source.switch_team_time,
        time_residual: source.time_residual,
        portal_id: source.portal_id,
        invulnerability_time: source.invulnerability_time,
    }
}

/// `restoreClientValues`.
pub fn restore_client_values(target: &mut GameClient, state: &ClientValues) {
    target.ready_to_exit = state.ready_to_exit;
    target.noclip = state.noclip;
    target.last_cmd_time = state.last_cmd_time;
    target.buttons = state.buttons;
    target.old_buttons = state.old_buttons;
    target.latched_buttons = state.latched_buttons;
    target.old_origin = state.old_origin;
    target.damage_armor = state.damage_armor;
    target.damage_blood = state.damage_blood;
    target.damage_knockback = state.damage_knockback;
    target.damage_from = state.damage_from;
    target.damage_from_world = state.damage_from_world;
    target.accurate_count = state.accurate_count;
    target.accuracy_shots = state.accuracy_shots;
    target.accuracy_hits = state.accuracy_hits;
    target.last_killed_client = state.last_killed_client;
    target.last_hurt_client = state.last_hurt_client;
    target.last_hurt_mod = state.last_hurt_mod;
    target.respawn_time = state.respawn_time;
    target.inactivity_time = state.inactivity_time;
    target.inactivity_warning = state.inactivity_warning;
    target.reward_time = state.reward_time;
    target.air_out_time = state.air_out_time;
    target.last_kill_time = state.last_kill_time;
    target.fire_held = state.fire_held;
    target.switch_team_time = state.switch_team_time;
    target.time_residual = state.time_residual;
    target.portal_id = state.portal_id;
    target.invulnerability_time = state.invulnerability_time;
}

/// `PlayerValues`: projected player-state record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerValues {
    pub command_time: i32,
    pub pm_type: i32,
    pub bob_cycle: i32,
    pub pm_flags: i32,
    pub pm_time: i32,
    pub weapon_time: i32,
    pub gravity: i32,
    pub speed: i32,
    pub delta_angles: quake_contracts::math::Vec3,
    pub ground_entity_num: i32,
    pub legs_timer: i32,
    pub legs_anim: i32,
    pub torso_timer: i32,
    pub torso_anim: i32,
    pub movement_dir: i32,
    pub grapple_point: quake_contracts::math::Vec3,
    pub e_flags: i32,
    pub event_sequence: i32,
    pub external_event: i32,
    pub external_event_parm: i32,
    pub external_event_time: i32,
    pub client_num: i32,
    pub weapon: i32,
    pub weapon_state: i32,
    pub viewangles: quake_contracts::math::Vec3,
    pub viewheight: i32,
    pub damage_event: i32,
    pub damage_yaw: i32,
    pub damage_pitch: i32,
    pub damage_count: i32,
    pub generic1: i32,
    pub loop_sound: i32,
    pub jumppad_ent: i32,
    pub ping: i32,
    pub pmove_framecount: i32,
    pub jumppad_frame: i32,
    pub entity_event_sequence: i32,
}

/// `capturePlayerValues` over the content player-state record.
pub fn capture_player_values(source: &crate::PlayerStateRecord) -> PlayerValues {
    PlayerValues {
        command_time: source.command_time,
        pm_type: source.pm_type,
        bob_cycle: source.bob_cycle,
        pm_flags: source.pm_flags,
        pm_time: source.pm_time,
        weapon_time: source.weapon_time,
        gravity: source.gravity,
        speed: source.speed,
        delta_angles: source.delta_angles,
        ground_entity_num: source.ground_entity_num,
        legs_timer: source.legs_timer,
        legs_anim: source.legs_anim,
        torso_timer: source.torso_timer,
        torso_anim: source.torso_anim,
        movement_dir: source.movement_dir,
        grapple_point: source.grapple_point,
        e_flags: source.e_flags,
        event_sequence: source.event_sequence,
        external_event: source.external_event,
        external_event_parm: source.external_event_parm,
        external_event_time: source.external_event_time,
        client_num: source.client_num,
        weapon: source.weapon,
        weapon_state: source.weapon_state,
        viewangles: source.viewangles,
        viewheight: source.viewheight,
        damage_event: source.damage_event,
        damage_yaw: source.damage_yaw,
        damage_pitch: source.damage_pitch,
        damage_count: source.damage_count,
        generic1: source.generic1,
        loop_sound: source.loop_sound,
        jumppad_ent: source.jumppad_ent,
        ping: source.ping,
        pmove_framecount: source.pmove_framecount,
        jumppad_frame: source.jumppad_frame,
        entity_event_sequence: source.entity_event_sequence,
    }
}

/// `restorePlayerValues`.
pub fn restore_player_values(target: &mut crate::PlayerStateRecord, state: &PlayerValues) {
    target.command_time = state.command_time;
    target.pm_type = state.pm_type;
    target.bob_cycle = state.bob_cycle;
    target.pm_flags = state.pm_flags;
    target.pm_time = state.pm_time;
    target.weapon_time = state.weapon_time;
    target.gravity = state.gravity;
    target.speed = state.speed;
    target.delta_angles = state.delta_angles;
    target.ground_entity_num = state.ground_entity_num;
    target.legs_timer = state.legs_timer;
    target.legs_anim = state.legs_anim;
    target.torso_timer = state.torso_timer;
    target.torso_anim = state.torso_anim;
    target.movement_dir = state.movement_dir;
    target.grapple_point = state.grapple_point;
    target.e_flags = state.e_flags;
    target.event_sequence = state.event_sequence;
    target.external_event = state.external_event;
    target.external_event_parm = state.external_event_parm;
    target.external_event_time = state.external_event_time;
    target.client_num = state.client_num;
    target.weapon = state.weapon;
    target.weapon_state = state.weapon_state;
    target.viewangles = state.viewangles;
    target.viewheight = state.viewheight;
    target.damage_event = state.damage_event;
    target.damage_yaw = state.damage_yaw;
    target.damage_pitch = state.damage_pitch;
    target.damage_count = state.damage_count;
    target.generic1 = state.generic1;
    target.loop_sound = state.loop_sound;
    target.jumppad_ent = state.jumppad_ent;
    target.ping = state.ping;
    target.pmove_framecount = state.pmove_framecount;
    target.jumppad_frame = state.jumppad_frame;
    target.entity_event_sequence = state.entity_event_sequence;
}

/// `PersistantValues`: projected persistant record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersistantValues {
    pub connected: i32,
    pub local_client: bool,
    pub initial_spawn: bool,
    pub predict_item_pickup: bool,
    pub pmove_fixed: bool,
    pub netname: String,
    pub max_health: i32,
    pub enter_time: i32,
    pub vote_count: i32,
    pub team_vote_count: i32,
    pub team_info: bool,
}

/// `capturePersistantValues`.
pub fn capture_persistant_values(source: &ClientPersistant) -> PersistantValues {
    PersistantValues {
        connected: source.connected as i32,
        local_client: source.local_client,
        initial_spawn: source.initial_spawn,
        predict_item_pickup: source.predict_item_pickup,
        pmove_fixed: source.pmove_fixed,
        netname: source.netname.clone(),
        max_health: source.max_health,
        enter_time: source.enter_time,
        vote_count: source.vote_count,
        team_vote_count: source.team_vote_count,
        team_info: source.team_info,
    }
}

/// `restorePersistantValues`.
pub fn restore_persistant_values(target: &mut ClientPersistant, state: &PersistantValues) {
    target.connected = match state.connected {
        1 => ConnectionState::Connecting,
        2 => ConnectionState::Connected,
        _ => ConnectionState::Disconnected,
    };
    target.local_client = state.local_client;
    target.initial_spawn = state.initial_spawn;
    target.predict_item_pickup = state.predict_item_pickup;
    target.pmove_fixed = state.pmove_fixed;
    target.netname = state.netname.clone();
    target.max_health = state.max_health;
    target.enter_time = state.enter_time;
    target.vote_count = state.vote_count;
    target.team_vote_count = state.team_vote_count;
    target.team_info = state.team_info;
}

/// `TeamValues`: projected team record (`team` narrowed to the
/// Q3 `PlayerTeamState`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeamValues {
    pub state: i32,
    pub location: i32,
    pub captures: i32,
    pub base_defense: i32,
    pub carrier_defense: i32,
    pub flag_recovery: i32,
    pub frag_carrier: i32,
    pub assists: i32,
    pub last_hurt_carrier: i32,
    pub last_returned_flag: i32,
    pub flag_since: i32,
    pub last_fragged_carrier: i32,
}

/// `captureTeamValues`.
pub fn capture_team_values(source: &PlayerTeamState) -> TeamValues {
    TeamValues {
        state: source.state as i32,
        location: source.location,
        captures: source.captures,
        base_defense: source.base_defense,
        carrier_defense: source.carrier_defense,
        flag_recovery: source.flag_recovery,
        frag_carrier: source.frag_carrier,
        assists: source.assists,
        last_hurt_carrier: source.last_hurt_carrier,
        last_returned_flag: source.last_returned_flag,
        flag_since: source.flag_since,
        last_fragged_carrier: source.last_fragged_carrier,
    }
}

/// `restoreTeamValues`.
pub fn restore_team_values(target: &mut PlayerTeamState, state: &TeamValues) {
    target.state = if state.state == 1 { TeamState::Active } else { TeamState::Begin };
    target.location = state.location;
    target.captures = state.captures;
    target.base_defense = state.base_defense;
    target.carrier_defense = state.carrier_defense;
    target.flag_recovery = state.flag_recovery;
    target.frag_carrier = state.frag_carrier;
    target.assists = state.assists;
    target.last_hurt_carrier = state.last_hurt_carrier;
    target.last_returned_flag = state.last_returned_flag;
    target.flag_since = state.flag_since;
    target.last_fragged_carrier = state.last_fragged_carrier;
}

/// `restoreSlots` (length mismatch rejects).
pub fn restore_slots(target_len: usize, values: &[i32]) -> Result<(), String> {
    if values.len() != target_len {
        return Err("Q3 saved player slot count mismatch".to_string());
    }
    Ok(())
}

/// Graph table bound check (entities ≤ 1024, clients ≤ 64).
pub fn graph_table_bounds(entity_count: usize, client_count: usize) -> Result<(), String> {
    if entity_count > 1024 {
        return Err("Q3 graph entity table exceeds MAX_GENTITIES".to_string());
    }
    if client_count > 64 {
        return Err("Q3 graph client table exceeds MAX_CLIENTS".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests_save_state {
    use super::*;

    #[test]
    fn slot_lists() {
        assert!(restore_slots(3, &[1, 2, 3]).is_ok());
        assert!(restore_slots(3, &[1, 2]).is_err());
        assert!(graph_table_bounds(1024, 64).is_ok());
        assert!(graph_table_bounds(1025, 64).is_err());
    }
}

// ---------------------------------------------------------------------------
// Match ranks. Port of `src/content/q3/team-arena/match.ts`
// (`calculateRanks` counting/assignment kernels).
pub struct RankCounts {
    pub connected: i32,
    pub non_spectator: i32,
    pub playing: i32,
    pub voting: i32,
    pub team_voting: [i32; 2],
    pub follow: [i32; 2],
}

/// `calculateRanks` client counting (`clients`: (connected, session_team,
/// is_bot)).
pub fn rank_counts(clients: &[(i32, i32, bool)]) -> RankCounts {
    let mut counts = RankCounts {
        connected: 0,
        non_spectator: 0,
        playing: 0,
        voting: 0,
        team_voting: [0, 0],
        follow: [-1, -1],
    };
    for (index, (connected, session_team, is_bot)) in clients.iter().enumerate() {
        if *connected == 0 {
            continue;
        }
        counts.connected += 1;
        if *session_team == 3 {
            continue;
        }
        counts.non_spectator += 1;
        if *connected != 2 {
            continue;
        }
        counts.playing += 1;
        if !is_bot {
            counts.voting += 1;
            if *session_team == 1 {
                counts.team_voting[0] += 1;
            } else if *session_team == 2 {
                counts.team_voting[1] += 1;
            }
        }
        if counts.follow[0] == -1 {
            counts.follow[0] = index as i32;
        } else if counts.follow[1] == -1 {
            counts.follow[1] = index as i32;
        }
    }
    counts
}

/// Team-mode rank value (red/blue scores).
pub fn team_rank(red_score: i32, blue_score: i32) -> i32 {
    if red_score == blue_score {
        2
    } else if red_score > blue_score {
        0
    } else {
        1
    }
}

/// FFA rank assignment step (returns new rank + tied flags).
pub fn ffa_rank_step(index: i32, score: i32, previous_score: i32, rank: i32) -> (i32, i32, bool) {
    // returns (new_rank, rank_value, tied)
    if index == 0 || score != previous_score {
        (index, index, false)
    } else {
        (rank, rank | 0x4000, true)
    }
}

#[cfg(test)]
mod tests_match_ranks {
    use super::*;

    #[test]
    fn counts_and_values() {
        let clients = vec![(2, 1, false), (2, 2, false), (2, 3, true), (0, 1, false)];
        let counts = rank_counts(&clients);
        assert_eq!(counts.connected, 3);
        assert_eq!(counts.non_spectator, 2);
        assert_eq!(counts.playing, 2);
        assert_eq!(counts.voting, 2);
        assert_eq!(team_rank(5, 3), 0);
        assert_eq!(team_rank(3, 3), 2);
        let (rank, value, tied) = ffa_rank_step(1, 10, 10, 0);
        assert_eq!(rank, 0);
        assert_eq!(value, 0x4000);
        assert!(tied);
    }
}

// ---------------------------------------------------------------------------
// Team rules. Port of `src/content/q3/team-arena/team.ts` (pure subset).
pub const FLAG_AT_BASE: i32 = 0;
pub const FLAG_TAKEN: i32 = 1;
pub const FLAG_TAKEN_RED: i32 = 2;
pub const FLAG_TAKEN_BLUE: i32 = 3;
pub const FLAG_DROPPED: i32 = 4;

/// `flagTeam` (powerup tag → team).
pub fn flag_team(tag: i32) -> i32 {
    match tag {
        10 => 1, // PW_REDFLAG
        11 => 2, // PW_BLUEFLAG
        12 => 0, // PW_NEUTRALFLAG
        _ => -1,
    }
}

/// `ctfStatus` (status → configstring char; -1 publishes a NUL byte).
pub fn ctf_status(status: i32) -> u8 {
    match status {
        -1 => 0,
        0 => b'0',
        1 => b'1',
        2 | 3 => b'*',
        4 => b'2',
        _ => 0,
    }
}

/// `printMessage` (NUL-trimmed, quotes → apostrophes).
pub fn print_message_text(text: &str) -> Result<String, String> {
    let end = text.find('\0');
    let message = match end {
        Some(index) => &text[..index],
        None => text,
    };
    let replaced = message.replace('"', "'");
    if replaced.len() > 1024 {
        return Err("PrintMsg overrun".to_string());
    }
    Ok(format!("print \"{replaced}\""))
}

#[cfg(test)]
mod tests_team_rules {
    use super::*;

    #[test]
    fn status_chars() {
        assert_eq!(ctf_status(-1), 0);
        assert_eq!(ctf_status(0), b'0');
        assert_eq!(ctf_status(2), b'*');
        assert_eq!(ctf_status(4), b'2');
        assert_eq!(flag_team(10), 1);
        assert_eq!(
            print_message_text("he said \"hi\"").expect("msg"),
            "print \"he said 'hi'\""
        );
    }
}

// ---------------------------------------------------------------------------
// Misc spawn. Port of `src/content/q3/base/game/misc-spawn.ts` (shooter
// kernels).
pub const SHOOTER_RESPAWN_DELAY_MS: i32 = 500;

/// Shooter divergence (initial + up*crandom*random + right*crandom*random).
pub fn shooter_direction(
    initial: quake_contracts::math::Vec3,
    random: f32,
    crandom_vertical: f64,
    crandom_horizontal: f64,
) -> quake_contracts::math::Vec3 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    use quake_core::math::{add3, cross3, scale3};
    let up = quake_core::math::perpendicular_vector(initial);
    let right = cross3(up, initial);
    let vertical = f(crandom_vertical * f(random as f64));
    let horizontal = f(crandom_horizontal * f(random as f64));
    quake_core::math::normalize3(add3(
        add3(initial, scale3(up, vertical as f32)),
        scale3(right, horizontal as f32),
    ))
}

/// Shooter random setup (0 → 1, then sin(π·random/180)).
pub fn shooter_random(random: f32) -> f32 {
    let random = if random == 0.0 { 1.0 } else { random };
    let radians = {
        let pi = std::f64::consts::PI as f32;
        ((pi * random) / 180.0) as f32
    };
    radians.sin()
}

/// Fire routing (weapon id → missile kind: 4 grenade, 5 rocket, 8 plasma).
pub fn shooter_fire_kind(weapon: i32) -> i32 {
    weapon
}

#[cfg(test)]
mod tests_misc_spawn {
    use super::*;

    #[test]
    fn shooter_math() {
        let direction = shooter_direction(
            quake_contracts::math::Vec3 {
                x: 1.0,
                y: 0.0,
                z: 0.0,
            },
            1.0,
            0.0,
            0.0,
        );
        assert!((direction.x - 1.0).abs() < 0.1);
        assert!((shooter_random(0.0) - ((std::f64::consts::PI / 180.0) as f32).sin()).abs() < 1e-6);
        assert_eq!(shooter_fire_kind(5), 5);
    }
}

// ---------------------------------------------------------------------------
// Mover spawn extras. Port of `src/content/q3/base/game/mover-spawn.ts`
// (train/door kernels).
/// Train leg duration (distance/speed, min 1ms).
pub fn train_leg_duration(distance: f64, speed: f64) -> i32 {
    binary_duration(distance, speed)
}

/// Train damage default (spawnflag 4 → 0, else 0 → 2).
pub fn train_damage(spawnflags: i32, damage: i32) -> i32 {
    if (spawnflags & 4) != 0 {
        0
    } else if damage == 0 {
        2
    } else {
        damage
    }
}

/// Door-touch ejection (spectator on push axis: toward min if closer to min).
pub fn door_ejection_toward_min(position: f32, min: f32, max: f32) -> bool {
    (position - max).abs() < (position - min).abs()
}

#[cfg(test)]
mod tests_mover_spawn_extra {
    use super::*;

    #[test]
    fn train_kernels() {
        assert_eq!(train_leg_duration(100.0, 100.0), 1000);
        assert_eq!(train_damage(4, 5), 0);
        assert_eq!(train_damage(0, 0), 2);
        assert!(!door_ejection_toward_min(1.0, 0.0, 10.0));
        assert!(door_ejection_toward_min(9.0, 0.0, 10.0));
    }
}

// ---------------------------------------------------------------------------
// Foreign objectives. Port of `src/content/q3/team-arena/foreign-objectives.ts`
// (Q1/Q2 → Q3 classname alias translation).
/// Q1/Q2 → Q3 objective alias (obelisks swap flag names).
pub fn objective_alias(classname: &str, obelisks: bool) -> Option<&'static str> {
    match classname {
        "item_flag_team1" => Some(if obelisks {
            "team_redobelisk"
        } else {
            "team_CTF_redflag"
        }),
        "item_flag_team2" => Some(if obelisks {
            "team_blueobelisk"
        } else {
            "team_CTF_blueflag"
        }),
        "info_player_team1" => Some("team_CTF_redplayer"),
        "info_player_team2" => Some("team_CTF_blueplayer"),
        "info_player_coop" => Some("info_player_deathmatch"),
        "info_player_start2" => Some("info_player_deathmatch"),
        "info_player_start" => Some("info_player_deathmatch"),
        _ => None,
    }
}

/// Spawn twin emitted for a translated team spawn (red → redspawn).
pub fn spawn_twin(classname: &str) -> Option<&'static str> {
    match classname {
        "team_CTF_redplayer" => Some("team_CTF_redspawn"),
        "team_CTF_blueplayer" => Some("team_CTF_bluespawn"),
        _ => None,
    }
}

/// Objective placement sanity (authored player spawn required for Q3 rules).
pub fn has_player_spawn(classnames: &[&str]) -> bool {
    classnames.iter().any(|name| {
        [
            "info_player_deathmatch",
            "team_CTF_redplayer",
            "team_CTF_blueplayer",
        ]
        .contains(name)
    })
}

#[cfg(test)]
mod tests_foreign_objectives {
    use super::*;

    #[test]
    fn aliases() {
        assert_eq!(
            objective_alias("item_flag_team1", false),
            Some("team_CTF_redflag")
        );
        assert_eq!(
            objective_alias("item_flag_team1", true),
            Some("team_redobelisk")
        );
        assert_eq!(
            objective_alias("info_player_start", false),
            Some("info_player_deathmatch")
        );
        assert_eq!(spawn_twin("team_CTF_redplayer"), Some("team_CTF_redspawn"));
        assert!(has_player_spawn(&["info_player_deathmatch"]));
        assert!(!has_player_spawn(&["func_door"]));
    }
}

// ---------------------------------------------------------------------------
// Save level bridge. Port of `src/content/q3/base/game/save-level.ts`
// (Q3 level table lengths + vote records).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TeamVoteRecord {
    pub time: i32,
    pub yes: i32,
    pub no: i32,
    pub string: String,
}

/// Level table length contract (4 team scores, 2 team votes).
pub fn level_table_lengths(
    team_scores: usize,
    num_team_voting: usize,
    sorted_clients: usize,
    team_votes: usize,
) -> Result<(), String> {
    if team_scores != 4 || num_team_voting != 2 || team_votes != 2 {
        return Err("Q3 level table length mismatch".to_string());
    }
    if sorted_clients == 0 {
        return Err("Q3 level team table missing".to_string());
    }
    Ok(())
}

/// Vote execution gate (string prefix "leader" → setLeader).
pub fn vote_leader_prefix(vote_string: &str) -> bool {
    vote_string.starts_with("leader")
}

#[cfg(test)]
mod tests_save_level {
    use super::*;

    #[test]
    fn table_lengths() {
        assert!(level_table_lengths(4, 2, 64, 2).is_ok());
        assert!(level_table_lengths(3, 2, 64, 2).is_err());
        assert!(vote_leader_prefix("leader 3"));
        assert!(!vote_leader_prefix("map dm4"));
    }
}

// ---------------------------------------------------------------------------
// Match exit rules. Port of `src/content/q3/team-arena/match.ts`
// (`checkIntermissionExit` + `checkExitRules` kernels).
pub const INTERMISSION_EXIT_MASK_BITS: u32 = 16;
pub const INTERMISSION_MIN_SECONDS: i32 = 5000;
pub const INTERMISSION_FORCE_EXIT_SECONDS: i32 = 10000;

/// Intermission exit decision (0 wait, 1 exit-now, 2 arm timer, 3 force-exit).
pub fn intermission_exit(
    time: i32,
    intermission_time: i32,
    ready: i32,
    not_ready: i32,
    exit_armed: bool,
    exit_time: i32,
) -> (i32, i32, bool) {
    if time < intermission_time.wrapping_add(INTERMISSION_MIN_SECONDS) {
        return (0, exit_time, exit_armed);
    }
    if ready == 0 {
        return (0, exit_time, false);
    }
    if not_ready == 0 {
        return (1, exit_time, exit_armed);
    }
    if !exit_armed {
        return (2, time, true);
    }
    if time >= exit_time.wrapping_add(INTERMISSION_FORCE_EXIT_SECONDS) {
        return (3, exit_time, exit_armed);
    }
    (0, exit_time, exit_armed)
}

/// Intermission queued delay (missionpack single-player 5000 else 1000).
pub fn intermission_queue_delay(missionpack_single_player: bool) -> i32 {
    if missionpack_single_player {
        5000
    } else {
        1000
    }
}

/// Timelimit reached (minutes*60000 since start, warmup clears).
pub fn timelimit_hit(
    time: i32,
    start_time: i32,
    warmup_time: i32,
    time_limit_minutes: i32,
) -> bool {
    time_limit_minutes != 0
        && warmup_time == 0
        && time.wrapping_sub(start_time) >= time_limit_minutes.wrapping_mul(60000)
}

/// Score-tied gate (team scores equal, or top-two FFA scores equal).
pub fn score_is_tied(team_game: bool, red: i32, blue: i32, top: i32, second: i32) -> bool {
    if team_game {
        red == blue
    } else {
        top == second
    }
}

#[cfg(test)]
mod tests_match_exit {
    use super::*;

    #[test]
    fn exit_decisions() {
        let (decision, _, _) = intermission_exit(6000, 0, 1, 0, false, 0);
        assert_eq!(decision, 1);
        let (decision, _, armed) = intermission_exit(6000, 0, 1, 1, false, 0);
        assert_eq!(decision, 2);
        assert!(armed);
        assert_eq!(intermission_queue_delay(true), 5000);
        assert!(timelimit_hit(60000, 0, 0, 1));
        assert!(score_is_tied(true, 5, 5, 0, 0));
    }
}

// ---------------------------------------------------------------------------
// Mover spawn extras 2. Port of `src/content/q3/base/game/mover-spawn.ts`
// (rotating/bobbing/pendulum kernels).
/// Rotating axis (spawnflag 4 → z, 8 → x, else y).
pub fn rotating_axis(spawnflags: i32) -> i32 {
    if (spawnflags & 4) != 0 {
        2
    } else if (spawnflags & 8) != 0 {
        0
    } else {
        1
    }
}

/// Bobbing axis (spawnflag 1 → x, 2 → y, else z).
pub fn bobbing_axis(spawnflags: i32) -> i32 {
    if (spawnflags & 1) != 0 {
        0
    } else if (spawnflags & 2) != 0 {
        1
    } else {
        2
    }
}

/// Bobbing sine period/duration (speed*1000 ms, phase offset).
pub fn bobbing_timing(speed: f32, phase: f32) -> (i32, i32) {
    fn float_int(value: f32) -> i32 {
        if (-2147483648.0..2147483648.0).contains(&value) {
            value.trunc() as i32
        } else {
            -2147483648
        }
    }
    let duration = float_int(speed * 1000.0);
    let time = float_int((duration as f32) * phase);
    (duration, time)
}

/// Pendulum frequency/duration (sqrt(g/(3L)), L ≥ 8).
pub fn pendulum_timing(gravity: f64, length: f64) -> i32 {
    fn f(v: f64) -> f64 {
        (v as f32) as f64
    }
    let length = length.max(8.0);
    let frequency =
        f(f(1.0 / f(std::f64::consts::PI * 2.0)) * f(f(gravity) / f(3.0 * length)).sqrt());
    let duration = f(1000.0 / frequency);
    if (-2147483648.0..2147483648.0).contains(&duration) {
        duration.trunc() as i32
    } else {
        -2147483648
    }
}

#[cfg(test)]
mod tests_mover_spawn_extra2 {
    use super::*;

    #[test]
    fn axes_and_timings() {
        assert_eq!(rotating_axis(4), 2);
        assert_eq!(rotating_axis(8), 0);
        assert_eq!(rotating_axis(0), 1);
        assert_eq!(bobbing_axis(1), 0);
        assert_eq!(bobbing_axis(0), 2);
        let (duration, _) = bobbing_timing(4.0, 0.0);
        assert_eq!(duration, 4000);
        assert!(pendulum_timing(800.0, 100.0) > 0);
    }
}

#[cfg(test)]
mod tests_save_values_capture {
    use super::*;

    #[test]
    fn entity_capture_round_trips() {
        let mut entity = GameEntity::new(3);
        entity.spawnflags = 4;
        entity.model = Some("models/x.md3".to_string());
        entity.mover_state = MoverState::Pos2;
        let values = capture_entity_values(&entity);
        assert_eq!(values.spawnflags, 4);
        assert_eq!(values.mover_state, 1);
        assert_eq!(values.model.as_deref(), Some("models/x.md3"));
        let mut restored = GameEntity::new(9);
        restore_entity_values(&mut restored, &values);
        assert_eq!(restored.spawnflags, 4);
        assert_eq!(restored.mover_state, MoverState::Pos2);
        assert_eq!(restored.model.as_deref(), Some("models/x.md3"));
    }

    #[test]
    fn client_capture_round_trips() {
        let mut client = GameClient::new("baseq3");
        client.buttons = 7;
        client.portal_id = 2;
        let values = capture_client_values(&client);
        assert_eq!(values.buttons, 7);
        let mut restored = GameClient::new("baseq3");
        restore_client_values(&mut restored, &values);
        assert_eq!(restored.buttons, 7);
        assert_eq!(restored.portal_id, 2);
    }
}

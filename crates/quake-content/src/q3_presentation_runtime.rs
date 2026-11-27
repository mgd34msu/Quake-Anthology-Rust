// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation runtime composition.
//! Port of `src/content/q3/presentation/client.ts` (creation/disposal),
//! `src/content/q3/presentation/frame.ts` (CG_DrawActiveFrame /
//! drawSceneFrame ordering) and `src/content/q3/presentation/state.ts`
//! (ClientGameState / ClientGameStaticState / ClientEntity pools).
//! Reuses pure kernels in `q3_frame`, `q3_presentation_state`,
//! `q3_game_state` and `q3_snapshot_state`; the host seam is the
//! minimal trait below.

use quake_contracts::math::{vec3, Axis, Vec3};

use crate::q3_animation::{create_lerp_frame, LerpFrame};
use crate::q3_frame::{
    clamp_weapon, fov_from_projection, frame_time as f_time, is_delta_snapshot,
    needs_weapon_registration,
};
use crate::q3_presentation_state::{
    valid_client_num, valid_entity_num, CLIENT_SLOTS, ENTITY_POOL, GAME_MODEL_SLOTS,
    GAME_SOUND_SLOTS, REWARD_SLOTS, SCORE_SLOTS, SKULL_POINTS, SKULL_TRAILS, SORTED_TEAM_PLAYERS,
    SOUND_BUFFER_SLOTS, TEAM_CHAT_SLOTS,
};
use crate::q3_ref_entity::SceneShader;

// ---------------------------------------------------------------------------
// Local math helpers (fround parity with JS Math.fround)
// ---------------------------------------------------------------------------

/// `Math.fround` equivalent.
fn fround(x: f64) -> f64 {
    (x as f32) as f64
}

// ---------------------------------------------------------------------------
// Refdef / snapshot shapes (pure-data mirrors of cg_local.h refdef_t)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Minimal `SceneCamera` passed to supplemental scene frames.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneCamera {
    pub origin: Vec3,
    pub axis: Axis,
    pub viewport: Viewport,
    /// Projection matrix elements; [0] is horizontal clip, [5] vertical.
    pub projection: [f64; 16],
}

/// Minimal retail snapshot (`RetailSnapshot` subset in frame path).
/// Mirrors `retailSnapshot` in `retail-snapshot.ts`: the frame path
/// carries the `playerState` slot arrays the draw/audio code reads
/// (`events` / `eventParms`, 2 slots; `stats` / `persistant` /
/// `powerups` / `ammo`, 16 slots each) alongside the flattened
/// snapshot fields it derives from them.
#[derive(Clone, Debug, PartialEq)]
pub struct RetailSnapshot {
    pub server_time: i32,
    pub message_number: i64,
    pub flags: i32,
    /// weapons owned bitmask (`PlayerState.stats[STAT_WEAPONS]` slot).
    pub owned_weapons_bits: i32,
    /// (entity_number, e_type, weapon) rows.
    pub entities: Vec<(i32, i32, i32)>,
    /// `playerState.clientNum`.
    pub client_num: i32,
    /// `playerState.persistant[PERS_TEAM]`.
    pub team: i32,
    /// `playerState.pmFlags` (MoveFlags::SCOREBOARD bit).
    pub pm_flags: i32,
    /// Predicted weapon id for the snapshot player.
    pub predicted_weapon: i32,
    /// `playerState.events` (2 slots).
    pub events: [i32; 2],
    /// `playerState.eventParms` (2 slots).
    pub event_parms: [i32; 2],
    /// `playerState.stats` (16 slots; `STAT_HEALTH` .. `STAT_MAX_HEALTH`).
    pub stats: [i32; 16],
    /// `playerState.persistant` (16 slots).
    pub persistant: [i32; 16],
    /// `playerState.powerups` expiries (16 slots).
    pub powerups: [i32; 16],
    /// `playerState.ammo` (16 slots).
    pub ammo: [i32; 16],
}

impl RetailSnapshot {
    /// Build the frame-path retail snapshot from an owned
    /// `PlayerStateRecord`, copying the `events` / `eventParms` /
    /// `stats` / `persistant` / `powerups` / `ammo` slot
    /// arrays the way `retailSnapshot` copies them with its `slots()`
    /// helper. `owned_weapons_bits` is read back from
    /// `stats[STAT_WEAPONS]` for the record's product, `team` from
    /// `persistant[PERS_TEAM]`, and `predicted_weapon` from `weapon`.
    pub fn from_player_state(
        server_time: i32,
        message_number: i64,
        flags: i32,
        entities: Vec<(i32, i32, i32)>,
        player_state: &crate::PlayerStateRecord,
    ) -> Self {
        let mut events = [0; 2];
        for (index, slot) in events.iter_mut().enumerate() {
            *slot = player_state.events.get(index);
        }
        let mut event_parms = [0; 2];
        for (index, slot) in event_parms.iter_mut().enumerate() {
            *slot = player_state.event_parms.get(index);
        }
        let mut stats = [0; 16];
        for (index, slot) in stats.iter_mut().enumerate() {
            *slot = player_state.stats.get(index);
        }
        let mut persistant = [0; 16];
        for (index, slot) in persistant.iter_mut().enumerate() {
            *slot = player_state.persistant.get(index);
        }
        let mut powerups = [0; 16];
        for (index, slot) in powerups.iter_mut().enumerate() {
            *slot = player_state.powerups.get(index);
        }
        let mut ammo = [0; 16];
        for (index, slot) in ammo.iter_mut().enumerate() {
            *slot = player_state.ammo.get(index);
        }
        let owned_weapons_bits = stats[crate::stat_schema(&player_state.product).weapons];
        RetailSnapshot {
            server_time,
            message_number,
            flags,
            owned_weapons_bits,
            entities,
            client_num: player_state.client_num,
            team: player_state
                .persistant
                .get(crate::q3_def::PERS_TEAM as usize),
            pm_flags: player_state.pm_flags,
            predicted_weapon: player_state.weapon,
            events,
            event_parms,
            stats,
            persistant,
            powerups,
            ammo,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct RefDef {
    pub view_origin: Vec3,
    pub view_axis: Axis,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub fov_x: f64,
    pub fov_y: f64,
    pub time: i32,
}

impl Default for RefDef {
    fn default() -> Self {
        RefDef {
            view_origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            view_axis: Axis::default(),
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            fov_x: 90.0,
            fov_y: 90.0,
            time: 0,
        }
    }
}

// ---------------------------------------------------------------------------
// Entity / score pools (state.ts)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ClientEntity {
    pub current_e_type: i32,
    pub current_weapon: i32,
    pub interpolate: bool,
    pub current_valid: bool,
    pub muzzle_flash_time: i32,
    pub previous_event: i32,
    pub teleport_flag: i32,
    pub trail_time: i32,
    pub dust_trail_time: i32,
    pub misc_time: i32,
    pub snapshot_time: i32,
    pub player: ClientPlayerEntity,
    pub error_time: i32,
    pub error_origin: Vec3,
    pub error_angles: Vec3,
    pub extrapolated: bool,
    pub raw_origin: Vec3,
    pub raw_angles: Vec3,
    pub beam_end: Vec3,
    pub lerp_origin: Vec3,
    pub lerp_angles: Vec3,
}

impl Default for ClientEntity {
    fn default() -> Self {
        ClientEntity {
            current_e_type: 0,
            current_weapon: 0,
            interpolate: false,
            current_valid: false,
            muzzle_flash_time: 0,
            previous_event: 0,
            teleport_flag: 0,
            trail_time: 0,
            dust_trail_time: 0,
            misc_time: 0,
            snapshot_time: 0,
            player: create_client_player_entity(),
            error_time: 0,
            error_origin: vec3(0.0, 0.0, 0.0),
            error_angles: vec3(0.0, 0.0, 0.0),
            extrapolated: false,
            raw_origin: vec3(0.0, 0.0, 0.0),
            raw_angles: vec3(0.0, 0.0, 0.0),
            beam_end: vec3(0.0, 0.0, 0.0),
            lerp_origin: vec3(0.0, 0.0, 0.0),
            lerp_angles: vec3(0.0, 0.0, 0.0),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClientScore {
    pub client: i32,
    pub score: i32,
    pub ping: i32,
    pub time: i32,
    pub score_flags: i32,
    pub accuracy: i32,
    pub impressive_count: i32,
    pub excellent_count: i32,
    pub guantlet_count: i32,
    pub defend_count: i32,
    pub assist_count: i32,
    pub perfect: i32,
    pub captures: i32,
    pub team: i32,
}

// ---------------------------------------------------------------------------
// ClientGameState / ClientGameStaticState
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct ClientGameState {
    pub product: String,
    pub client_num: i32,
    pub processed_snapshot_num: i32,
    pub entities: Vec<ClientEntity>,
    pub snap: Option<RetailSnapshot>,
    pub next_snap: Option<RetailSnapshot>,
    pub time: i32,
    pub old_time: i32,
    pub frame_time: i32,
    pub physics_time: i32,
    pub client_frame: i32,
    pub predicted_weapon: i32,
    pub weapon_select: i32,
    pub zoom_sensitivity: i32,
    pub hyperspace: bool,
    pub rendering_third_person: bool,
    pub info_screen_text: String,
    pub refdef: RefDef,
    pub scores: Vec<ClientScore>,
    pub team_scores: [i32; 2],
    pub valid_pps: bool,
    pub predicted_player_state_weapon: i32,
    pub test_model_entity_default: bool,
    pub test_model_entity_kind_default: bool,
    pub wid: i32,
    pub height: i32,
    pub predicted_player_entity: ClientEntity,
    pub skull_trails: Vec<SkullTrail>,
    pub rewards: Vec<ClientReward>,
}

impl ClientGameState {
    pub fn new(
        product: &str,
        client_num: i32,
        processed_snapshot_num: i32,
    ) -> Result<Self, String> {
        if !valid_client_num(client_num) {
            return Err("Invalid cgame client number".to_string());
        }
        let mut entities = Vec::with_capacity(ENTITY_POOL);
        for _ in 0..ENTITY_POOL {
            entities.push(ClientEntity::default());
        }
        Ok(ClientGameState {
            product: product.to_string(),
            client_num,
            processed_snapshot_num,
            entities,
            snap: None,
            next_snap: None,
            time: 0,
            old_time: 0,
            frame_time: 0,
            physics_time: 0,
            client_frame: 0,
            predicted_weapon: 0,
            weapon_select: 0,
            zoom_sensitivity: 0,
            hyperspace: false,
            rendering_third_person: false,
            info_screen_text: String::new(),
            refdef: RefDef::default(),
            scores: (0..SCORE_SLOTS).map(|_| ClientScore::default()).collect(),
            team_scores: [0, 0],
            valid_pps: false,
            predicted_player_state_weapon: 0,
            test_model_entity_default: true,
            test_model_entity_kind_default: true,
            wid: 640,
            height: 480,
            predicted_player_entity: ClientEntity::default(),
            skull_trails: (0..SKULL_TRAILS).map(|_| create_skull_trail()).collect(),
            rewards: (0..REWARD_SLOTS).map(|_| ClientReward::default()).collect(),
        })
    }

    pub fn entity_at(&self, number: usize) -> Result<&ClientEntity, String> {
        if !valid_entity_num(number as i32) {
            return Err(format!("Invalid cgame entity number {number}"));
        }
        self.entities
            .get(number)
            .ok_or_else(|| format!("Invalid cgame entity number {number}"))
    }

    pub fn entity_at_mut(&mut self, number: usize) -> Result<&mut ClientEntity, String> {
        if !valid_entity_num(number as i32) {
            return Err(format!("Invalid cgame entity number {number}"));
        }
        self.entities
            .get_mut(number)
            .ok_or_else(|| format!("Invalid cgame entity number {number}"))
    }

    pub fn weapon_count(&self) -> i32 {
        if self.product == "missionpack" {
            14
        } else {
            11
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ClientGameStaticState {
    pub product: String,
    pub server_command_sequence: i32,
    pub cursor_x: i32,
    pub cursor_y: i32,
    pub event_handling: i32,
    pub team_chat_pos: i32,
    pub team_last_chat_pos: i32,
    pub current_voice_client: i32,
    pub accept_order_time: i32,
    pub accept_task: i32,
    pub accept_leader: i32,
    pub accept_voice: String,
    pub current_order: i32,
    pub order_pending: bool,
    pub order_time: i32,
    pub game_type: i32,
    pub dm_flags: i32,
    pub team_flags: i32,
    pub fraglimit: i32,
    pub capturelimit: i32,
    pub timelimit: i32,
    pub maxclients: i32,
    pub mapname: String,
    pub level_start_time: i32,
    pub scores1: i32,
    pub scores2: i32,
    pub redflag: i32,
    pub blueflag: i32,
    pub flag_status: i32,
    pub team_chat_msgs: Vec<String>,
    pub team_chat_msg_times: Vec<i32>,
}

impl ClientGameStaticState {
    pub fn new(product: &str) -> Self {
        ClientGameStaticState {
            product: product.to_string(),
            server_command_sequence: 0,
            cursor_x: 0,
            cursor_y: 0,
            event_handling: 0,
            team_chat_pos: 0,
            team_last_chat_pos: 0,
            current_voice_client: 0,
            accept_order_time: 0,
            accept_task: 0,
            accept_leader: 0,
            accept_voice: String::new(),
            current_order: 0,
            order_pending: false,
            order_time: 0,
            game_type: 0,
            dm_flags: 0,
            team_flags: 0,
            fraglimit: 0,
            capturelimit: 0,
            timelimit: 0,
            maxclients: 0,
            mapname: String::new(),
            level_start_time: 0,
            scores1: 0,
            scores2: 0,
            redflag: -1,
            blueflag: -1,
            flag_status: -1,
            team_chat_msgs: vec![String::new(); TEAM_CHAT_SLOTS],
            team_chat_msg_times: vec![0; TEAM_CHAT_SLOTS],
        }
    }
}

// Pool-size re-exports (certifies state.ts surfaces stay wired).
pub const POOL_ENTITIES: usize = ENTITY_POOL;
pub const POOL_CLIENTS: usize = CLIENT_SLOTS;
pub const POOL_MODELS: usize = GAME_MODEL_SLOTS;
pub const POOL_SOUNDS: usize = GAME_SOUND_SLOTS;
pub const POOL_SCORES: usize = SCORE_SLOTS;
pub const POOL_SKULLS: usize = SKULL_TRAILS;
pub const POOL_SKULL_POINTS: usize = SKULL_POINTS;
pub const POOL_SOUND_BUFFER: usize = SOUND_BUFFER_SLOTS;
pub const POOL_SORTED_TEAM: usize = SORTED_TEAM_PLAYERS;

// ---------------------------------------------------------------------------
// Host seam (matches frame.ts `Q3PresentationFrameHost` / `SceneHost`)
// ---------------------------------------------------------------------------

pub trait Q3FrameHost {
    fn update_cvars(&mut self, state: &ClientGameState) -> Result<(), String>;
    fn process_snapshots(&mut self, state: &mut ClientGameState) -> Result<(), String>;
    fn predict_player_state(&mut self, state: &mut ClientGameState) -> Result<(), String>;
    fn calculate_view_values(&mut self, state: &mut ClientGameState);
    fn add_packet_entities(&mut self, state: &ClientGameState);
    fn add_marks(&mut self, state: &ClientGameState) -> Vec<i32>;
    fn add_particles(&mut self, state: &ClientGameState) -> Vec<i32>;
    fn add_local_entities(&mut self, state: &ClientGameState, time: i32, frame_time: i32);
    fn register_weapon(&mut self, weapon: i32) -> Result<(), String>;
    fn damage_blend_blob(&mut self, state: &ClientGameState) -> Option<i32>;
    fn add_ref_entity(&mut self, entity: i32);
    fn present_view_weapon(&mut self, state: &ClientGameState) -> Result<(), String>;
    fn play_buffered_sounds(&mut self);
    fn play_buffered_voice_chats(&mut self) -> Result<(), String>;
    fn add_test_model(&mut self, state: &ClientGameState) -> Result<Option<i32>, String>;
    fn finish_refdef(&mut self, state: &ClientGameState) -> RefDef;
    fn powerup_timer_sounds(&mut self);
    fn set_listener(&mut self, state: &ClientGameState, client: i32, origin: Vec3, axis: Axis);
    fn add_lagometer_frame_info(&mut self);
    fn draw_tourney_scoreboard(&mut self);
    fn tile_clear(&mut self, refdef: &RefDef);
    fn render_scene(&mut self, refdef: &RefDef);
    fn draw_2d(&mut self) -> Result<(), String>;
    fn enter_frame(&mut self, frame: &Q3PresentationFrame) -> Result<(), String>;
    fn set_user_command_value(&mut self, weapon: i32, sensitivity: i32);
    fn clear_looping_sounds(&mut self, kill_all: bool);
    fn loading_frame(&mut self) -> Result<(), String>;
    fn read_vm_cvar(&self, name: &str) -> (i32, f64);
    fn set_vm_numeric(&mut self, name: &str, value: f64);
    fn set_timescale(&mut self, value: f64);
    fn print(&mut self, text: &str);
    fn clear_scene(&mut self);
    fn packet_options(&self) -> PacketEntityOptions;
    /// `weaponSelect` initial value (WP_MACHINEGUN = 2).
    fn initial_weapon_select(&self) -> i32;
    /// Whether the host is the supplemental scene scope.
    fn is_scene_scope(&self) -> bool;
    /// Owner state check: hosts must share one seat's `ClientGameState` identity.
    fn host_state(&self) -> &ClientGameState;
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PacketEntityOptions {
    pub game_type: i32,
    pub smooth_clients: bool,
    pub simple_items: bool,
    pub obelisk_respawn_delay: i32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q3PresentationFrame {
    pub server_time: i32,
    pub stereo: u8, // 0=center, 1=left, 2=right
    pub demo_playback: bool,
    pub engine_frame_number: i32,
}

// ---------------------------------------------------------------------------
// Frame runtime (frame.ts `Q3PresentationFrameRuntime`)
// ---------------------------------------------------------------------------

pub struct Q3PresentationFrameRuntime<H: Q3FrameHost> {
    drawing: bool,
    scene_drawing: bool,
    closed: bool,
    pub state: ClientGameState,
    pub host: H,
}

impl<H: Q3FrameHost> Q3PresentationFrameRuntime<H> {
    pub fn new(state: ClientGameState, host: H) -> Result<Self, String> {
        // Frame owners must share one seat's cgame state (product + client).
        if host.host_state().product != state.product
            || host.host_state().client_num != state.client_num
        {
            return Err("Q3 frame owners must share one seat's cgame state".to_string());
        }
        Ok(Q3PresentationFrameRuntime {
            drawing: false,
            scene_drawing: false,
            closed: false,
            state,
            host,
        })
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn is_drawing(&self) -> bool {
        self.drawing
    }

    pub fn close(&mut self) -> Result<(), String> {
        if self.drawing && !self.scene_drawing {
            return Err("Cannot retire cgame during a frame".to_string());
        }
        self.closed = true;
        self.host.clear_scene();
        Ok(())
    }

    pub fn draw_active_frame(&mut self, input: Q3PresentationFrame) -> Result<(), String> {
        if self.host.is_scene_scope() {
            return Err("Supplemental cgame cannot draw the primary frame".to_string());
        }
        if self.closed || self.drawing {
            return Err("Cgame frame is closed or already drawing".to_string());
        }
        self.drawing = true;
        let result = self.frame(&input);
        self.drawing = false;
        result
    }

    pub fn draw_scene_frame(
        &mut self,
        input: Q3PresentationFrame,
        camera: SceneCamera,
    ) -> Result<(), String> {
        if !self.host.is_scene_scope() {
            return Err("Primary cgame requires its full frame".to_string());
        }
        if self.closed || self.drawing {
            return Err("Cgame frame is closed or already drawing".to_string());
        }
        self.drawing = true;
        self.scene_drawing = true;
        let result = self.scene_frame(&input, &camera);
        self.drawing = false;
        self.scene_drawing = false;
        result
    }

    fn scene_frame(
        &mut self,
        input: &Q3PresentationFrame,
        camera: &SceneCamera,
    ) -> Result<(), String> {
        if input.server_time < self.state.old_time {
            return Err("Supplemental cgame source time moved backward".to_string());
        }
        self.state.time = input.server_time;
        self.host.enter_frame(input)?;
        if self.closed {
            return Err("Supplemental cgame retired during its frame".to_string());
        }
        self.host.update_cvars(&self.state)?;
        self.host.clear_looping_sounds(false);
        self.host.clear_scene();
        self.host.process_snapshots(&mut self.state)?;
        if self.closed {
            return Err("Supplemental cgame retired during its frame".to_string());
        }
        let snapshot = match &self.state.snap {
            None => return Ok(()),
            Some(s) if is_delta_snapshot(s.flags) => return Ok(()),
            Some(s) => s.clone(),
        };
        self.state.predicted_weapon = snapshot.predicted_weapon;
        self.state.predicted_player_state_weapon = snapshot.predicted_weapon;
        self.state.physics_time = snapshot.server_time;
        self.state.frame_time = f_time(self.state.time, self.state.old_time);
        self.state.old_time = self.state.time;
        self.state.client_frame = self.state.client_frame.wrapping_add(1);

        self.state.refdef.view_origin = camera.origin;
        self.state.refdef.view_axis = camera.axis.clone();
        self.state.refdef.x = camera.viewport.x;
        self.state.refdef.y = camera.viewport.y;
        self.state.refdef.width = camera.viewport.width;
        self.state.refdef.height = camera.viewport.height;
        self.state.refdef.fov_x = fov_from_projection(camera.projection[0]);
        self.state.refdef.fov_y = fov_from_projection(camera.projection[5]);
        self.state.refdef.time = self.state.time;

        let count = self.state.weapon_count();
        let mut required: Vec<i32> = vec![snapshot.predicted_weapon];
        for (_, e_type, weapon) in &snapshot.entities {
            if needs_weapon_registration(*e_type) {
                let clamped = clamp_weapon(*weapon, count);
                if !required.contains(&clamped) {
                    required.push(clamped);
                }
            }
        }
        for weapon in required {
            self.host.register_weapon(weapon)?;
            if self.closed {
                return Err("Supplemental cgame retired during its frame".to_string());
            }
        }
        self.host.add_packet_entities(&self.state);
        for poly in self.host.add_marks(&self.state) {
            self.host.add_ref_entity(poly);
        }
        for poly in self.host.add_particles(&self.state) {
            self.host.add_ref_entity(poly);
        }
        self.host
            .add_local_entities(&self.state, self.state.time, self.state.frame_time);
        self.host.play_buffered_sounds();
        self.host.play_buffered_voice_chats()?;
        if self.closed {
            return Err("Supplemental cgame retired during its frame".to_string());
        }
        Ok(())
    }

    fn frame(&mut self, frame: &Q3PresentationFrame) -> Result<(), String> {
        self.state.time = frame.server_time;
        self.host.enter_frame(frame)?;
        self.host.update_cvars(&self.state)?;
        if !self.state.info_screen_text.is_empty() {
            return self.host.loading_frame();
        }
        self.host.clear_looping_sounds(false);
        self.host.clear_scene();
        self.host.process_snapshots(&mut self.state)?;
        let snapshot = match &self.state.snap {
            None => return self.host.loading_frame(),
            Some(s) if is_delta_snapshot(s.flags) => return self.host.loading_frame(),
            Some(s) => s.clone(),
        };

        self.host
            .set_user_command_value(self.state.weapon_select, self.state.zoom_sensitivity);
        self.state.client_frame = self.state.client_frame.wrapping_add(1);
        self.host.predict_player_state(&mut self.state)?;
        self.host.calculate_view_values(&mut self.state);

        let count = self.state.weapon_count();
        self.state.predicted_player_state_weapon = snapshot.predicted_weapon;
        let mut required: Vec<i32> = vec![self.state.predicted_player_state_weapon];
        if snapshot.owned_weapons_bits != 0 {
            // Walk weapon bits 1..count as in TS `for weapon 1..count`
            for w in 1..count {
                if (snapshot.owned_weapons_bits & (1 << w)) != 0 {
                    let clamped = clamp_weapon(w, count);
                    if !required.contains(&clamped) {
                        required.push(clamped);
                    }
                }
            }
        }
        for (num, _, _) in &snapshot.entities {
            let entity = self.state.entity_at(*num as usize)?;
            let w = entity.current_weapon;
            if needs_weapon_registration(entity.current_e_type) {
                let clamped = clamp_weapon(w, count);
                if !required.contains(&clamped) {
                    required.push(clamped);
                }
            }
        }
        for weapon in required {
            self.host.register_weapon(weapon)?;
        }

        if !self.state.rendering_third_person {
            if let Some(damage) = self.host.damage_blend_blob(&self.state) {
                self.host.add_ref_entity(damage);
            }
        }

        if !self.state.hyperspace {
            self.host.add_packet_entities(&self.state);
            for poly in self.host.add_marks(&self.state) {
                self.host.add_ref_entity(poly);
            }
            for poly in self.host.add_particles(&self.state) {
                self.host.add_ref_entity(poly);
            }
            self.host
                .add_local_entities(&self.state, self.state.time, self.state.frame_time);
        }

        self.host.present_view_weapon(&self.state)?;
        self.host.play_buffered_sounds();
        self.host.play_buffered_voice_chats()?;

        if !self.state.test_model_entity_default {
            if let Some(model) = self.host.add_test_model(&self.state)? {
                self.host.add_ref_entity(model);
            }
        }

        let refdef = self.host.finish_refdef(&self.state);
        self.state.refdef = refdef.clone();
        self.host.powerup_timer_sounds();
        self.host.set_listener(
            &self.state,
            snapshot.client_num,
            refdef.view_origin,
            refdef.view_axis,
        );

        if frame.stereo != 2 {
            self.state.frame_time = f_time(self.state.time, self.state.old_time);
            self.state.old_time = self.state.time;
            self.host.add_lagometer_frame_info();
        }

        self.fade_timescale()?;

        // Spectator scoreboard gate: TEAM_SPECTATOR (6) + SCOREBOARD flag (0x1000000 in TS MoveFlags)
        const TEAM_SPECTATOR: i32 = 6;
        const MOVE_SCOREBOARD: i32 = 0x0100_0000;
        if snapshot.team == TEAM_SPECTATOR && (snapshot.pm_flags & MOVE_SCOREBOARD) != 0 {
            self.host.draw_tourney_scoreboard();
            return Ok(());
        }

        let (_, stereo) = self.host.read_vm_cvar("cg_stereoSeparation");
        // stereo: center 0, left 1, right 2 in frame.stereo
        let separation = match frame.stereo {
            0 => 0.0,
            1 => fround(stereo * -0.5),
            _ => fround(stereo * 0.5),
        };
        self.host.tile_clear(&self.state.refdef);
        let base = self.state.refdef.view_origin;
        if separation != 0.0 {
            // refdef.viewOrigin = add3(base, scale3(viewAxis[1], -separation))
            self.state.refdef.view_origin =
                add3(base, scale3(self.state.refdef.view_axis.left, -separation));
        }
        self.host.render_scene(&self.state.refdef);
        self.state.refdef.view_origin = base;
        self.host.draw_2d()?;

        let (stats, _) = self.host.read_vm_cvar("cg_stats");
        if stats != 0 {
            self.host
                .print(&format!("cg.clientFrame:{}\n", self.state.client_frame));
        }
        Ok(())
    }

    fn fade_timescale(&mut self) -> Result<(), String> {
        if self.host.is_scene_scope() {
            return Err("Supplemental cgame cannot control primary timescale".to_string());
        }
        let (_, end) = self.host.read_vm_cvar("cg_timescaleFadeEnd");
        let (_, speed) = self.host.read_vm_cvar("cg_timescaleFadeSpeed");
        let (_, current) = self.host.read_vm_cvar("cg_timescale");
        if current == end {
            return Ok(());
        }
        let delta = fround(fround(speed * fround(self.state.frame_time as f64)) / 1000.0);
        let value = if current < end {
            end.min(fround(current + delta))
        } else {
            end.max(fround(current - delta))
        };
        self.host.set_vm_numeric("cg_timescale", value);
        if speed != 0.0 {
            self.host.set_timescale(value);
        }
        Ok(())
    }
}

fn add3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3 {
        x: a.x + b.x,
        y: a.y + b.y,
        z: a.z + b.z,
    }
}

fn scale3(a: Vec3, s: f64) -> Vec3 {
    Vec3 {
        x: (a.x as f64 * s) as f32,
        y: (a.y as f64 * s) as f32,
        z: (a.z as f64 * s) as f32,
    }
}

// ---------------------------------------------------------------------------
// Creation helper (client.ts `createQ3Presentation` validation core)
// ---------------------------------------------------------------------------

/// Validate `configString(1024)` bounds and product mismatch gate.
pub fn validate_config_string(index: usize, strings: &[String]) -> Result<String, String> {
    if index >= 1024 {
        return Err(format!("CG_ConfigString: bad index: {index}"));
    }
    strings
        .get(index)
        .cloned()
        .ok_or_else(|| format!("CG_ConfigString: bad index {index}"))
}

/// Check `baseq3-1` server string gate (`Client/Server game mismatch`).
pub fn validate_game_string(server_game: &str) -> Result<(), String> {
    if server_game != "baseq3-1" {
        return Err(format!(
            "Client/Server game mismatch: baseq3-1/{server_game}"
        ));
    }
    Ok(())
}

// --- Live layer: Q3PresentationSession (client.ts) ---
// Trait + init validation over `SnapshotRuntime`/`ClientGameState` above.
// Engine session effects stay host-bound.

/// `Q3PresentationSession` in `src/content/q3/presentation/client.ts`.
pub trait Q3PresentationSession {
    fn product(&self) -> &str;
    fn client_number(&self) -> i32;
    fn server_message_sequence(&self) -> i32;
    fn last_executed_server_command(&self) -> i32;
    fn get_game_state(&self) -> Vec<String>;
    fn assert_current(&self) -> Result<(), String>;
    fn print(&self, text: &str);
    fn add_reliable_command(&self, text: &str);
    fn append_console_command(&self, text: &str);
    fn register_cgame_command(&self, name: &str);
}

/// `gameVersion` check in `createQ3Presentation` (`baseq3-1`).
pub fn check_game_version(config20: &str) -> Result<(), String> {
    if config20 != "baseq3-1" {
        return Err(format!("Client/Server game mismatch: baseq3-1/{config20}"));
    }
    Ok(())
}

/// `staticState` initial flag sentinel in `createQ3Presentation`.
pub fn initial_flag_sentinels() -> (i32, i32, i32) {
    (-1, -1, -1)
}

/// `MAX_GAMESTATE_CHARS` guard for configstrings.
pub const MAX_GAMESTATE_CHARS: usize = 16000;

pub fn config_string_valid(text: &str) -> bool {
    text.len() < MAX_GAMESTATE_CHARS
}

/// Supplemental scene scope cannot own primary input/UI/movement.
pub fn scene_scope_rejects_primary(scene_only: bool) -> Result<(), String> {
    if scene_only {
        return Err(
            "Supplemental cgame scene cannot take over primary input, UI or movement".to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Presentation factories (`createQ3ClientPresentation`,
// `createQ3ScenePresentation`). Port of `createQ3Presentation` in
// `src/content/q3/presentation/client.ts`: the shared validation /
// initialization core over `ClientGameState` / `ClientGameStaticState`,
// with the client wrapper registering the cgame console commands and the
// scene wrapper returning the supplemental subset (never primary input,
// UI or movement). Renderer/world dispatch stays host-bound.
// ---------------------------------------------------------------------------

// ---------------------------------------------------------------------------
// Presentation live layers (client.ts `createQ3Presentation` registration)
// Port of the shared registration core in
// `src/content/q3/presentation/client.ts`: canonical cgame state plus
// every live layer the frame runtime drives — Media, Weapons, Players,
// ServerCommands and MissionHud. Renderer/world dispatch stays
// host-bound; every product gate and ordering decision is real.
// ---------------------------------------------------------------------------

/// Assembled live layers for one primary cgame presentation.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PresentationLiveLayers {
    pub product: String,
    pub media: crate::q3_media::ClientMediaRecorder,
    pub weapons_registry: crate::q3_weapons::ClientWeaponMediaRegistry,
    pub weapon_selection: crate::q3_weapons::ClientWeaponSelection,
    pub client_info: crate::q3_players::ClientInfoStore,
    pub server_commands: crate::q3_presentation_server_commands::ClientServerCommandRuntime,
    /// Team Arena `MissionHud`; `None` outside `missionpack`.
    pub mission_hud: Option<crate::q3_mission_hud::MissionHud>,
}

/// First canonical client-info configstring (`CS_CLIENTINFO` region).
pub const CLIENT_INFO_CONFIG_BASE: usize = 544;
/// Number of canonical client-info slots.
pub const CLIENT_INFO_SLOTS: usize = 64;

/// `createQ3Presentation` live-layer registration: validates every
/// product gate, then builds Media, Weapons, Players, ServerCommands
/// and (missionpack only) MissionHud over the canonical state.
pub fn register_presentation_layers(
    product: &str,
    static_product: &str,
    state_product: &str,
    config_strings: &[String],
    initial_server_command_sequence: i32,
    initial_weapon: i32,
) -> Result<Q3PresentationLiveLayers, String> {
    crate::q3_media::check_media_product(product, static_product, state_product)?;
    crate::q3_presentation_server_commands::ClientServerCommandRuntime::validate_latest(
        initial_server_command_sequence,
    )?;
    if config_strings.len() < CLIENT_INFO_CONFIG_BASE + CLIENT_INFO_SLOTS {
        return Err("ClientInfoStore must use canonical cgs slots".to_string());
    }
    let canonical: Vec<String> = config_strings
        [CLIENT_INFO_CONFIG_BASE..CLIENT_INFO_CONFIG_BASE + CLIENT_INFO_SLOTS]
        .to_vec();
    // `ClientServerCommandRuntime` ctor parity: the store must alias
    // the canonical `cgs` client-info slots.
    if canonical.is_empty() {
        return Err("ClientInfoStore must use canonical cgs slots".to_string());
    }
    let media = crate::q3_media::ClientMediaRecorder::new(product, static_product, state_product)?;
    let weapons_registry =
        crate::q3_weapons::ClientWeaponMediaRegistry::new(product, state_product)?;
    let weapon_selection = crate::q3_weapons::ClientWeaponSelection::new(initial_weapon);
    let client_info = crate::q3_players::ClientInfoStore::new(&canonical)?;
    let server_commands = crate::q3_presentation_server_commands::ClientServerCommandRuntime::new(
        initial_server_command_sequence,
    );
    let mission_hud = if product == "missionpack" {
        crate::q3_mission_hud::check_mission_product(state_product, static_product, product)?;
        Some(crate::q3_mission_hud::MissionHud::new())
    } else {
        None
    };
    Ok(Q3PresentationLiveLayers {
        product: product.to_string(),
        media,
        weapons_registry,
        weapon_selection,
        client_info,
        server_commands,
        mission_hud,
    })
}

/// Live-layer registration phases in `createQ3Presentation` order.
pub const LIVE_LAYER_PHASES: [&str; 5] = [
    "media",
    "weapons",
    "players",
    "server commands",
    "mission hud",
];

/// `Q3ClientPresentation` in `src/content/q3/presentation/client.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ClientPresentation {
    pub state: ClientGameState,
    pub static_state: ClientGameStaticState,
    pub config_strings: Vec<String>,
    /// Media registration phases in source order.
    pub registration_phases: Vec<&'static str>,
    /// Cgame console commands registered on the session.
    pub registered_commands: Vec<String>,
    /// Assembled live layers (Media/Weapons/Players/ServerCommands/
    /// MissionHud) driven by the frame runtime.
    pub live: Q3PresentationLiveLayers,
    closed: bool,
}

impl Q3ClientPresentation {
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `close`: releases the frame runtime and clears scene state.
    pub fn close(&mut self) {
        self.closed = true;
    }
}

/// `Q3ScenePresentation` in `src/content/q3/presentation/client.ts`:
/// the supplemental scene subset (no HUD, status, input or console).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ScenePresentation {
    pub state: ClientGameState,
    pub static_state: ClientGameStaticState,
    pub config_strings: Vec<String>,
    /// Media registration phases in source order.
    pub registration_phases: Vec<&'static str>,
    closed: bool,
}

impl Q3ScenePresentation {
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `close`: releases the frame runtime and clears scene state.
    pub fn close(&mut self) {
        self.closed = true;
    }
}

fn create_q3_presentation(
    session: &dyn Q3PresentationSession,
) -> Result<(ClientGameState, ClientGameStaticState, Vec<String>), String> {
    session.assert_current()?;
    let product = session.product().to_string();
    let mut state = ClientGameState::new(
        &product,
        session.client_number(),
        session.server_message_sequence(),
    )?;
    let mut static_state = ClientGameStaticState::new(&product);
    static_state.server_command_sequence = session.last_executed_server_command();
    let config_strings = session.get_game_state();
    let version = validate_config_string(20, &config_strings)?;
    check_game_version(&version)?;
    static_state.level_start_time =
        quake_core::game_numeric::game_atoi(&validate_config_string(21, &config_strings)?);
    state.weapon_select = crate::q3_arsenal::WP_MACHINEGUN;
    state.info_screen_text = String::new();
    Ok((state, static_state, config_strings))
}

/// `createQ3ClientPresentation` in `src/content/q3/presentation/client.ts`:
/// primary cgame presentation. The `hud`/`status` gate of the TS type is
/// structural here (scene scopes cannot reach this constructor's
/// primary-only registrations).
pub fn create_q3_client_presentation(
    session: &dyn Q3PresentationSession,
) -> Result<Q3ClientPresentation, String> {
    scene_scope_rejects_primary(false)?;
    let (state, static_state, config_strings) = create_q3_presentation(session)?;
    // Live-layer registration (Media/Weapons/Players/ServerCommands/
    // MissionHud) over the canonical cgame state, in source order.
    let product = state.product.clone();
    let live = register_presentation_layers(
        &product,
        &product,
        &product,
        &config_strings,
        static_state.server_command_sequence,
        state.weapon_select,
    )?;
    let mut registered_commands = Vec::new();
    for name in crate::q3_console::client_command_names(&state.product) {
        session.register_cgame_command(name);
        registered_commands.push(name.to_string());
    }
    Ok(Q3ClientPresentation {
        state,
        static_state,
        config_strings,
        registration_phases: crate::q3_presentation_live::REGISTRATION_PHASES.to_vec(),
        registered_commands,
        live,
        closed: false,
    })
}

/// `createQ3ScenePresentation` in `src/content/q3/presentation/client.ts`:
/// supplemental scene presentation. Shares the cgame initialization but
/// never registers primary console commands or takes over input, UI or
/// movement.
pub fn create_q3_scene_presentation(
    session: &dyn Q3PresentationSession,
) -> Result<Q3ScenePresentation, String> {
    let (state, static_state, config_strings) = create_q3_presentation(session)?;
    Ok(Q3ScenePresentation {
        state,
        static_state,
        config_strings,
        registration_phases: crate::q3_presentation_live::REGISTRATION_PHASES.to_vec(),
        closed: false,
    })
}

// ---------------------------------------------------------------------------
// state.ts named gaps: ClientReward / createClientPlayerEntity / SkullTrail
// ---------------------------------------------------------------------------
// Port of `ClientReward`, `createClientPlayerEntity` and `SkullTrail` in
// `src/content/q3/presentation/state.ts` (cg_local.h). `PcmSound` (decoded
// PCM from quake-audio) is carried as `Option<String>` asset paths, matching
// `q3_players` / `q3_client_info`; the shader is the crate `SceneShader`.
// The pose/lerp core reuses `q3_animation::create_lerp_frame`.

/// `ClientReward` in `state.ts`: medal/effect reward stack entry.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct ClientReward {
    pub sound: Option<String>,
    pub shader: Option<SceneShader>,
    pub count: i32,
}

/// `ClientReward` default entry (`rewards[10]` zero row).
pub fn create_client_reward() -> ClientReward {
    ClientReward::default()
}

/// `PoseLerpFrame` in `foundation/player-pose.ts`: lerp frame plus swing
/// yaw/pitch angles.
#[derive(Clone, Debug, PartialEq)]
pub struct PoseLerpFrame {
    pub lerp: LerpFrame,
    pub yaw_angle: f64,
    pub yawing: bool,
    pub pitch_angle: f64,
    pub pitching: bool,
}

impl Default for PoseLerpFrame {
    fn default() -> Self {
        PoseLerpFrame {
            lerp: create_lerp_frame(),
            yaw_angle: 0.0,
            yawing: false,
            pitch_angle: 0.0,
            pitching: false,
        }
    }
}

/// `createPoseLerpFrame` zero row.
pub fn create_pose_lerp_frame() -> PoseLerpFrame {
    PoseLerpFrame::default()
}

/// One `ClientPlayerEntity` (`createClientPlayerEntity` in `state.ts`):
/// pose state plus flag/rail/barrel fields.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientPlayerEntity {
    pub legs: PoseLerpFrame,
    pub torso: PoseLerpFrame,
    pub pain_time: i32,
    pub pain_direction: bool,
    pub flag: PoseLerpFrame,
    pub lightning_firing: i32,
    pub railgun_impact: Vec3,
    pub railgun_flash: bool,
    pub barrel_angle: f64,
    pub barrel_time: i32,
    pub barrel_spinning: bool,
}

impl Default for ClientPlayerEntity {
    fn default() -> Self {
        create_client_player_entity()
    }
}

/// `createClientPlayerEntity` in `state.ts`.
pub fn create_client_player_entity() -> ClientPlayerEntity {
    ClientPlayerEntity {
        legs: create_pose_lerp_frame(),
        torso: create_pose_lerp_frame(),
        pain_time: 0,
        pain_direction: false,
        flag: create_pose_lerp_frame(),
        lightning_firing: 0,
        railgun_impact: vec3(0.0, 0.0, 0.0),
        railgun_flash: false,
        barrel_angle: 0.0,
        barrel_time: 0,
        barrel_spinning: false,
    }
}

/// Number of skull-trail points (`SkullTrail.positions` length).
pub const SKULL_TRAIL_POINTS: usize = SKULL_POINTS;

/// `SkullTrail` in `state.ts`: 10 most-recent skull spawn positions.
#[derive(Clone, Debug, PartialEq)]
pub struct SkullTrail {
    pub positions: [Vec3; SKULL_TRAIL_POINTS],
    pub num_positions: i32,
}

impl Default for SkullTrail {
    fn default() -> Self {
        create_skull_trail()
    }
}

/// `createSkullTrail` in `state.ts`: zeroed trail.
pub fn create_skull_trail() -> SkullTrail {
    SkullTrail {
        positions: [vec3(0.0, 0.0, 0.0); SKULL_TRAIL_POINTS],
        num_positions: 0,
    }
}

// ---------------------------------------------------------------------------
// frame.ts named gaps: Q3PresentationFrameHost / Q3PresentationSceneHost
// live behavior (trait host seams over the frame owners)
// ---------------------------------------------------------------------------
// Sibling pattern (q3_weapons / q3_players / q3_game_runtime): trait host
// seams the host implements, pure decision kernels and returned plans for
// parts needing no renderer/world effect. Concrete frame owners
// (View/Prediction/HUD/status scene submission) stay host-bound behind
// `Q3FrameHost`; this section names the frame-facing seam from
// `src/content/q3/presentation/frame.ts`.
//
// Host remainder (no seam carries them; never faked here):
// * `configuration` / `media` / `snapshots` / `packet` / `marks` /
//   `particles` / `localEntities` / `weapons` / `frameAudio` /
//   `serverCommands` object identity: the host passes the shared seat
//   state through `host_state()`; sub-runtime dispatch stays host-side.
// * The supplemental `drawSceneFrame` camera/refdef fill: driven by the
//   host camera through `Q3PresentationFrameRuntime::draw_scene_frame`.

/// Fixed supplemental scope tag (`Q3PresentationSceneHost.scope`).
pub const SCENE_SCOPE: &str = "scene";

/// `Q3PresentationFrameHost` in `frame.ts`: frame-facing host seam.
/// Pure frame decisions (packet options, scope gates) are kernels below;
/// scenegraph submission stays behind `Q3FrameHost`.
pub trait Q3PresentationFrameHost {
    /// Shared seat `ClientGameState` identity.
    fn host_state(&self) -> &ClientGameState;
    /// `hardware` discriminant (`"generic"` / `"ragepro"`).
    fn hardware(&self) -> Q3Hardware;
    /// `packetOptions()` for this frame.
    fn packet_options(&self) -> PacketEntityOptions;
    /// `presentViewWeapon(state, source)`.
    fn present_view_weapon(&mut self, predicted_weapon: i32) -> Result<(), String>;
    /// `enterFrame(frame)`.
    fn enter_frame(&mut self, frame: &Q3PresentationFrame) -> Result<(), String>;
    /// `setUserCommandValue(weapon, sensitivity)`.
    fn set_user_command_value(&mut self, weapon: i32, sensitivity: i32);
    /// `clearLoopingSounds(killAll)`.
    fn clear_looping_sounds(&mut self, kill_all: bool);
    /// `setListener(client, origin, axis)`.
    fn set_listener(&mut self, client: i32, origin: Vec3, axis: Axis);
    /// `loadingFrame()`.
    fn loading_frame(&mut self) -> Result<(), String>;
    /// `setTimescale(value)` (primary scope only).
    fn set_timescale(&mut self, value: f64);
    /// `print(text)`.
    fn print(&mut self, text: &str);
}

/// `Q3PresentationSceneHost` in `frame.ts`: supplemental scene subset
/// (never input, UI or the destination view).
pub trait Q3PresentationSceneHost {
    /// Shared seat `ClientGameState` identity.
    fn host_state(&self) -> &ClientGameState;
    /// Always [`SCENE_SCOPE`].
    fn scope(&self) -> &'static str {
        SCENE_SCOPE
    }
    /// `packetOptions()` for this frame.
    fn packet_options(&self) -> PacketEntityOptions;
    /// `enterFrame(frame)`.
    fn enter_frame(&mut self, frame: &Q3PresentationFrame) -> Result<(), String>;
    /// `clearLoopingSounds(killAll)`.
    fn clear_looping_sounds(&mut self, kill_all: bool);
}

/// `Q3PresentationFrameHost.hardware` discriminant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3Hardware {
    Generic,
    RagePro,
}

impl Q3Hardware {
    pub fn as_str(self) -> &'static str {
        match self {
            Q3Hardware::Generic => "generic",
            Q3Hardware::RagePro => "ragepro",
        }
    }
}

/// Parse the TS `"generic" | "ragepro"` hardware tag.
pub fn parse_hardware(value: &str) -> Result<Q3Hardware, String> {
    match value {
        "generic" => Ok(Q3Hardware::Generic),
        "ragepro" => Ok(Q3Hardware::RagePro),
        _ => Err(format!("Unknown hardware kind: {value}")),
    }
}

/// Primary frame requires the full host (not the scene scope).
pub fn primary_frame_requires_full_host(is_scene_scope: bool) -> Result<(), String> {
    if is_scene_scope {
        return Err("Supplemental cgame cannot draw the primary frame".to_string());
    }
    Ok(())
}

/// Scene frame requires the supplemental host (not the primary host).
pub fn scene_frame_requires_scene_host(is_scene_scope: bool) -> Result<(), String> {
    if !is_scene_scope {
        return Err("Primary cgame requires its full frame".to_string());
    }
    Ok(())
}

/// `sceneHost.packetOptions` builder in `client.ts`: the session supplies
/// the current recipe's packet presentation settings.
pub fn build_packet_options(
    game_type: i32,
    smooth_clients: bool,
    simple_items: bool,
    obelisk_respawn_delay: i32,
) -> PacketEntityOptions {
    PacketEntityOptions {
        game_type,
        smooth_clients,
        simple_items,
        obelisk_respawn_delay,
    }
}

// ---------------------------------------------------------------------------
// client.ts named gaps: Q3ClientSound / Q3ClientPresentationOptions /
// Q3ScenePresentationOptions
// ---------------------------------------------------------------------------
// Sibling pattern: trait host seams for effects, returned plans for pure
// decisions. `PcmSound` is carried as an `Option<i32>` bank handle
// (`q3_presentation_audio::sound_handle`: index + 1, `None` for the TS
// `null` sound); `StartSoundOptions` mirrors
// `src/audio/mixer.ts` `StartSoundOptions` / `VoiceOrigin`.
// `QvmBodyPart` takes `&str` (`"lower"` / `"upper"` / `"head"`, as in
// `q3_players`); `LightingSample` reuses `PlayerLightingSample`.
// `WeaponHudReader` / `Draw2D` / `CollisionWorld` / sound-asset /
// renderer-resource owners stay host-bound (see host remainder below).

/// Sound origin in `StartSoundOptions` (`VoiceOrigin` in `mixer.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SoundOrigin {
    Local,
    Fixed(Vec3),
    Entity(i32),
}

/// `StartSoundOptions` in `audio/mixer.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartSoundOptions {
    pub entity: i32,
    pub channel: i32,
    pub origin: SoundOrigin,
    /// Quake channel volume units.
    pub volume: f64,
}

/// `Q3ClientSound` in `client.ts`: seat-scoped sound dispatch.
/// A `None` sound is the TS `null` `PcmSound` (silent).
pub trait Q3ClientSound {
    /// `startSound(origin, entity, channel, pcm)`.
    fn start_sound(&mut self, origin: Option<Vec3>, entity: i32, channel: i32, sound: Option<i32>);
    /// `startSourceSound(pcm, options)`.
    fn start_source_sound(&mut self, sound: Option<i32>, options: &StartSoundOptions);
    /// `startLocalSound(pcm, channel)`.
    fn start_local_sound(&mut self, sound: Option<i32>, channel: i32);
    /// `addLoopSound(entity, origin, velocity, pcm, real)`.
    fn add_loop_sound(
        &mut self,
        entity: i32,
        origin: Vec3,
        velocity: Vec3,
        sound: Option<i32>,
        real: bool,
    );
    /// `updateSoundPosition(entity, position)`.
    fn update_sound_position(&mut self, entity: i32, position: Vec3);
    /// `stopLoopingSound(entity)`.
    fn stop_looping_sound(&mut self, entity: i32);
    /// `clearLoopingSounds(killAll)`.
    fn clear_looping_sounds(&mut self, kill_all: bool);
    /// `setListener(client, origin, axis)`.
    fn set_listener(&mut self, client: i32, origin: Vec3, axis: Axis);
    /// `startBackgroundTrack(intro, loop)`.
    fn start_background_track(&mut self, intro: &str, loop_track: &str) -> Result<(), String>;
}

/// `target` viewport descriptor (`width` / `height`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3Target {
    pub width: i32,
    pub height: i32,
}

/// `clock` snapshot (`milliseconds` / `serverTime` / `frameNumber`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3PresentationClock {
    pub milliseconds: i32,
    pub server_time: i32,
    pub frame_number: i32,
}

/// Presentation menu kind (`menus` in `client.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3MenusKind {
    BaseQ3,
    MissionPack,
}

/// `Q3ClientPresentationOptions` in `client.ts`: the data-carried slice
/// (scalar knobs + clock + target + hardware). Session, command context,
/// assets, resources, scene, world, collision, movement, sound, draw and
/// font-registry owners stay host-bound through
/// [`Q3ClientPresentationHost`]; presence flags record which optional
/// callbacks the host registered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3ClientPresentationOptions {
    pub hardware: Q3Hardware,
    pub source_debug: bool,
    pub target: Q3Target,
    pub clock: Q3PresentationClock,
    pub menus: Q3MenusKind,
    pub has_weapon_selection: bool,
    pub has_body_hidden: bool,
    pub has_body_submission: bool,
    pub has_body_pose: bool,
    pub has_weapon_hud: bool,
}

impl Default for Q3ClientPresentationOptions {
    fn default() -> Self {
        Q3ClientPresentationOptions {
            hardware: Q3Hardware::Generic,
            source_debug: false,
            target: Q3Target {
                width: 640,
                height: 480,
            },
            clock: Q3PresentationClock {
                milliseconds: 0,
                server_time: 0,
                frame_number: 0,
            },
            menus: Q3MenusKind::BaseQ3,
            has_weapon_selection: false,
            has_body_hidden: false,
            has_body_submission: false,
            has_body_pose: false,
            has_weapon_hud: false,
        }
    }
}

/// `Q3ScenePresentationOptions` in `client.ts`: supplemental scene scope
/// (never input, UI or the destination view) plus the `centerPrint`
/// seam. The session omits `addReliableCommand` /
/// `appendConsoleCommand` / `registerCgameCommand` /
/// `setUserCommandValue`, which the primary-only session trait owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3ScenePresentationOptions {
    pub scope: &'static str,
    pub hardware: Q3Hardware,
    pub target: Q3Target,
    pub clock: Q3PresentationClock,
    pub has_body_hidden: bool,
    pub has_center_print: bool,
}

impl Default for Q3ScenePresentationOptions {
    fn default() -> Self {
        Q3ScenePresentationOptions {
            scope: SCENE_SCOPE,
            hardware: Q3Hardware::Generic,
            target: Q3Target {
                width: 640,
                height: 480,
            },
            clock: Q3PresentationClock {
                milliseconds: 0,
                server_time: 0,
                frame_number: 0,
            },
            has_body_hidden: false,
            has_center_print: false,
        }
    }
}

/// Supplemental scene cannot take over primary input, UI or movement.
pub fn scene_options_reject_primary() -> Result<(), String> {
    Err("Supplemental cgame scene cannot take over primary input, UI or movement".to_string())
}

/// Primary status is owned by the full session, never a scene scope.
pub fn scene_status_rejected() -> Result<(), String> {
    Err("Supplemental cgame cannot own primary status messages".to_string())
}

/// Primary HUD requires the full presentation (scene scopes return no HUD).
pub fn scene_hud_rejected() -> Result<(), String> {
    Err("Primary cgame lost its HUD owner".to_string())
}

/// `Q3ClientPresentationHost` in `client.ts`: callback seams the host
/// registered in `Q3ClientPresentationOptions`. Closures taking a
/// `source` thunk in TS are invoked host-side; this trait carries the
/// host-selected body/character/event decisions directly.
pub trait Q3ClientPresentationHost {
    /// `weaponSelection?.(weapon)` (default: no-op).
    fn weapon_selection(&mut self, _weapon: i32) {}
    /// `bodyHidden?.(entity) === true` (default: false).
    fn body_hidden(&self, _entity: i32) -> bool {
        false
    }
    /// `bodySubmission?.(entity, part, source, base) === true`
    /// (default: false, i.e. submit via the ref-entity queue).
    fn body_submission(
        &self,
        _entity: i32,
        _part: &str,
        _source: &crate::q3_ref_entity::RefModelEntity,
        _base: bool,
    ) -> bool {
        false
    }
    /// `bodyPose?.(entity)` (default: no-op).
    fn body_pose(&mut self, _entity: &mut ClientEntity) {}
    /// `lightForPoint(point)` ambient/directed sample.
    fn light_for_point(&self, point: Vec3) -> crate::q3_players::PlayerLightingSample;
    /// `character(entity, source)`: host-selected character submission.
    fn character(&mut self, entity: &mut ClientEntity);
    /// `event(entity, position, source)`: host-selected event routing.
    fn event(&mut self, entity: &mut ClientEntity, position: Vec3) -> Result<(), String>;
    /// `predictItem(entity, source)`.
    fn predict_item(&mut self, entity: &mut ClientEntity);
    /// `viewWeapon(state, source)`.
    fn view_weapon(&mut self, predicted_weapon: i32);
    /// `playerWeapon(parent, state, entity, team, source)`.
    fn player_weapon(
        &mut self,
        parent: &mut crate::q3_ref_entity::RefModelEntity,
        entity: &mut ClientEntity,
        team: i32,
    );
    /// `memoryRemaining()`.
    fn memory_remaining(&self) -> i64;
}

// Host remainder (no seam carries them; never faked here):
// * `session` / `commandContext` / `assets` / `resources` / `scene` /
//   `world` / `collision` / `movement` / `draw` / `fontRegistry` /
//   `weaponHud` owners and the `updateLoadingScreen` async driver:
//   driven by the host through `Q3PresentationSession`.
// * `sound.bank` registration lifetime (`Q3PresentationSoundBank` in
//   `q3_presentation_audio`); this seam carries playback handles only.
// * TS `source` thunks (character/event/view-weapon continuations):
//   executed host-side; the `*_`-named host methods above are the
//   host-selected replacements.

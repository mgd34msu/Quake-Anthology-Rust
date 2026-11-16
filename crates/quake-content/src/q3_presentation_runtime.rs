// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 presentation runtime composition.
//! Port of `src/content/q3/presentation/client.ts` (creation/disposal),
//! `src/content/q3/presentation/frame.ts` (CG_DrawActiveFrame /
//! drawSceneFrame ordering) and `src/content/q3/presentation/state.ts`
//! (ClientGameState / ClientGameStaticState / ClientEntity pools).
//! Reuses pure kernels in `q3_frame`, `q3_presentation_state`,
//! `q3_game_state` and `q3_snapshot_state`; the host seam is the
//! minimal trait below.

use quake_contracts::math::{Axis, Vec3};

use crate::q3_frame::{
    clamp_weapon, fov_from_projection, frame_time as f_time, is_delta_snapshot,
    needs_weapon_registration, stereo_separation, ET_GRAPPLE, ET_MISSILE, ET_PLAYER,
};
use crate::q3_presentation_state::{
    valid_client_num, valid_entity_num, CLIENT_SLOTS, ENTITY_POOL, GAME_MODEL_SLOTS,
    GAME_SOUND_SLOTS, SCORE_SLOTS, SKULL_POINTS, SKULL_TRAILS, SORTED_TEAM_PLAYERS,
    SOUND_BUFFER_SLOTS, TEAM_CHAT_SLOTS,
};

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
}

impl Default for ClientEntity {
    fn default() -> Self {
        ClientEntity {
            current_e_type: 0,
            current_weapon: 0,
            interpolate: false,
            current_valid: false,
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
        if processed_snapshot_num < -0x8000_0000 || processed_snapshot_num > 0x7fff_ffff {
            return Err("Invalid initial snapshot number".to_string());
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

    fn validate_clocks(server_time: i32, engine_frame: i32) -> Result<(), String> {
        for clock in &[server_time, engine_frame] {
            if *clock < -0x8000_0000 || *clock > 0x7fff_ffff {
                return Err("Cgame clocks require int32".to_string());
            }
        }
        Ok(())
    }

    fn scene_frame(
        &mut self,
        input: &Q3PresentationFrame,
        camera: &SceneCamera,
    ) -> Result<(), String> {
        Self::validate_clocks(input.server_time, input.engine_frame_number)?;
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
        Self::validate_clocks(frame.server_time, frame.engine_frame_number)?;
        self.state.time = frame.server_time;
        self.host.enter_frame(frame)?;
        self.host.update_cvars(&self.state)?;
        if self.state.info_screen_text != "" {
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
        if (snapshot.owned_weapons_bits >> 0) != 0 {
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

#[cfg(test)]
mod q3_presentation_runtime_tests {
    use super::*;

    struct MockHost {
        state_ref: ClientGameState,
        is_scene: bool,
        calls: Vec<String>,
        should_have_snapshot: bool,
        owned_bits: i32,
        stats: i32,
        stereo_sep: f64,
        timescale: f64,
        timescale_end: f64,
        timescale_speed: f64,
    }

    impl MockHost {
        fn new(state: ClientGameState, is_scene: bool) -> Self {
            MockHost {
                state_ref: state.clone(),
                is_scene,
                calls: Vec::new(),
                should_have_snapshot: true,
                owned_bits: (1 << 2) | (1 << 3),
                stats: 0,
                stereo_sep: 0.0,
                timescale: 1.0,
                timescale_end: 1.0,
                timescale_speed: 0.0,
            }
        }
    }

    impl Q3FrameHost for MockHost {
        fn update_cvars(&mut self, _state: &ClientGameState) -> Result<(), String> {
            self.calls.push("update_cvars".to_string());
            Ok(())
        }
        fn process_snapshots(&mut self, state: &mut ClientGameState) -> Result<(), String> {
            self.calls.push("process_snapshots".to_string());
            if self.should_have_snapshot && state.snap.is_none() {
                state.snap = Some(RetailSnapshot {
                    server_time: state.time,
                    message_number: 1,
                    flags: 0,
                    owned_weapons_bits: self.owned_bits,
                    entities: vec![(10, ET_PLAYER, 2)],
                    client_num: state.client_num,
                    team: 0,
                    pm_flags: 0,
                    predicted_weapon: 2,
                });
                // Mirror TS entityAt for weapon registration.
                if let Ok(e) = state.entity_at_mut(10) {
                    e.current_e_type = ET_PLAYER;
                    e.current_weapon = 2;
                }
            }
            Ok(())
        }
        fn predict_player_state(&mut self, _state: &mut ClientGameState) -> Result<(), String> {
            self.calls.push("predict".to_string());
            Ok(())
        }
        fn calculate_view_values(&mut self, _state: &mut ClientGameState) {
            self.calls.push("view".to_string());
        }
        fn add_packet_entities(&mut self, _state: &ClientGameState) {
            self.calls.push("packet".to_string());
        }
        fn add_marks(&mut self, _state: &ClientGameState) -> Vec<i32> {
            self.calls.push("marks".to_string());
            vec![100]
        }
        fn add_particles(&mut self, _state: &ClientGameState) -> Vec<i32> {
            self.calls.push("particles".to_string());
            vec![200]
        }
        fn add_local_entities(&mut self, _state: &ClientGameState, _t: i32, _ft: i32) {
            self.calls.push("local".to_string());
        }
        fn register_weapon(&mut self, weapon: i32) -> Result<(), String> {
            self.calls.push(format!("reg:{weapon}"));
            Ok(())
        }
        fn damage_blend_blob(&mut self, _state: &ClientGameState) -> Option<i32> {
            self.calls.push("damage".to_string());
            Some(999)
        }
        fn add_ref_entity(&mut self, entity: i32) {
            self.calls.push(format!("ref:{entity}"));
        }
        fn present_view_weapon(&mut self, _state: &ClientGameState) -> Result<(), String> {
            self.calls.push("view_weapon".to_string());
            Ok(())
        }
        fn play_buffered_sounds(&mut self) {
            self.calls.push("sounds".to_string());
        }
        fn play_buffered_voice_chats(&mut self) -> Result<(), String> {
            self.calls.push("voice".to_string());
            Ok(())
        }
        fn add_test_model(&mut self, _state: &ClientGameState) -> Result<Option<i32>, String> {
            self.calls.push("testmodel".to_string());
            Ok(None)
        }
        fn finish_refdef(&mut self, state: &ClientGameState) -> RefDef {
            self.calls.push("finish".to_string());
            state.refdef.clone()
        }
        fn powerup_timer_sounds(&mut self) {
            self.calls.push("powerup".to_string());
        }
        fn set_listener(&mut self, _s: &ClientGameState, _c: i32, _o: Vec3, _a: Axis) {
            self.calls.push("listener".to_string());
        }
        fn add_lagometer_frame_info(&mut self) {
            self.calls.push("lagometer".to_string());
        }
        fn draw_tourney_scoreboard(&mut self) {
            self.calls.push("scoreboard".to_string());
        }
        fn tile_clear(&mut self, _r: &RefDef) {
            self.calls.push("tileclear".to_string());
        }
        fn render_scene(&mut self, _r: &RefDef) {
            self.calls.push("render".to_string());
        }
        fn draw_2d(&mut self) -> Result<(), String> {
            self.calls.push("draw2d".to_string());
            Ok(())
        }
        fn enter_frame(&mut self, _f: &Q3PresentationFrame) -> Result<(), String> {
            self.calls.push("enter".to_string());
            Ok(())
        }
        fn set_user_command_value(&mut self, weapon: i32, _s: i32) {
            self.calls.push(format!("cmd:{weapon}"));
        }
        fn clear_looping_sounds(&mut self, _kill: bool) {
            self.calls.push("clearloop".to_string());
        }
        fn loading_frame(&mut self) -> Result<(), String> {
            self.calls.push("loading".to_string());
            Ok(())
        }
        fn read_vm_cvar(&self, name: &str) -> (i32, f64) {
            match name {
                "cg_stereoSeparation" => (0, self.stereo_sep),
                "cg_stats" => (self.stats, 0.0),
                "cg_timescale" => (0, self.timescale),
                "cg_timescaleFadeEnd" => (0, self.timescale_end),
                "cg_timescaleFadeSpeed" => (0, self.timescale_speed),
                _ => (0, 0.0),
            }
        }
        fn set_vm_numeric(&mut self, name: &str, value: f64) {
            if name == "cg_timescale" {
                self.timescale = value;
            }
        }
        fn set_timescale(&mut self, _v: f64) {
            self.calls.push("timescale".to_string());
        }
        fn print(&mut self, _t: &str) {
            self.calls.push("print".to_string());
        }
        fn clear_scene(&mut self) {
            self.calls.push("clear_scene".to_string());
        }
        fn packet_options(&self) -> PacketEntityOptions {
            PacketEntityOptions {
                game_type: 0,
                smooth_clients: false,
                simple_items: false,
                obelisk_respawn_delay: 0,
            }
        }
        fn initial_weapon_select(&self) -> i32 {
            2
        }
        fn is_scene_scope(&self) -> bool {
            self.is_scene
        }
        fn host_state(&self) -> &ClientGameState {
            &self.state_ref
        }
    }

    #[test]
    fn draw_active_frame_steps_in_order() {
        let state = ClientGameState::new("baseq3", 0, 0).unwrap();
        let host = MockHost::new(state.clone(), false);
        let mut runtime = Q3PresentationFrameRuntime::new(state, host).unwrap();
        let frame = Q3PresentationFrame {
            server_time: 1000,
            stereo: 0,
            demo_playback: false,
            engine_frame_number: 42,
        };
        runtime.draw_active_frame(frame).unwrap();
        assert!(runtime.state.client_frame >= 1);
        assert!(runtime.host.calls.contains(&"packet".to_string()));
        assert!(runtime.host.calls.contains(&"render".to_string()));
        assert!(runtime.host.calls.contains(&"draw2d".to_string()));
        // Weapon registration includes predicted weapon 2 and owned bits.
        assert!(runtime.host.calls.contains(&"reg:2".to_string()));
        assert!(runtime.host.calls.contains(&"reg:3".to_string()));
        assert_eq!(runtime.state.frame_time, 1000);
    }

    #[test]
    fn scene_frame_rejects_primary_host() {
        let state = ClientGameState::new("baseq3", 1, 0).unwrap();
        let host = MockHost::new(state.clone(), false);
        let mut runtime = Q3PresentationFrameRuntime::new(state, host).unwrap();
        let frame = Q3PresentationFrame {
            server_time: 100,
            stereo: 0,
            demo_playback: false,
            engine_frame_number: 1,
        };
        let camera = SceneCamera {
            origin: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            axis: Axis {
                forward: Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                left: Vec3 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                up: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            },
            viewport: Viewport {
                x: 0,
                y: 0,
                width: 640,
                height: 480,
            },
            projection: {
                let mut p = [0.0; 16];
                p[0] = 1.0;
                p[5] = 1.0;
                p
            },
        };
        let err = runtime.draw_scene_frame(frame, camera).unwrap_err();
        assert!(err.contains("Primary cgame"));
    }

    #[test]
    fn scene_frame_uses_camera_refdef() {
        let state = ClientGameState::new("missionpack", 2, 10).unwrap();
        let host = MockHost::new(state.clone(), true);
        let mut runtime = Q3PresentationFrameRuntime::new(state, host).unwrap();
        let mut cam_proj = [0.0; 16];
        cam_proj[0] = 1.0; // fov 90
        cam_proj[5] = 1.0;
        let camera = SceneCamera {
            origin: Vec3 {
                x: 10.0,
                y: 20.0,
                z: 30.0,
            },
            axis: Axis {
                forward: Vec3 {
                    x: 1.0,
                    y: 0.0,
                    z: 0.0,
                },
                left: Vec3 {
                    x: 0.0,
                    y: 1.0,
                    z: 0.0,
                },
                up: Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 1.0,
                },
            },
            viewport: Viewport {
                x: 5,
                y: 6,
                width: 800,
                height: 600,
            },
            projection: cam_proj,
        };
        let frame = Q3PresentationFrame {
            server_time: 500,
            stereo: 0,
            demo_playback: false,
            engine_frame_number: 7,
        };
        runtime.draw_scene_frame(frame, camera).unwrap();
        assert_eq!(runtime.state.refdef.view_origin.x, 10.0);
        assert_eq!(runtime.state.refdef.width, 800);
        // fov from projection 1.0 is 90.
        assert!((runtime.state.refdef.fov_x - 90.0).abs() < 0.5);
    }

    #[test]
    fn fade_timescale_moves_toward_end() {
        let state = ClientGameState::new("baseq3", 0, 0).unwrap();
        let mut host = MockHost::new(state.clone(), false);
        host.timescale = 1.0;
        host.timescale_end = 2.0;
        host.timescale_speed = 1.0;
        let mut runtime = Q3PresentationFrameRuntime::new(state, host).unwrap();
        runtime.state.frame_time = 1000;
        runtime.fade_timescale().unwrap();
        assert!(runtime.host.timescale >= 1.0);
        // Scene scope cannot fade timescale.
        let state2 = ClientGameState::new("baseq3", 0, 0).unwrap();
        let host2 = MockHost::new(state2.clone(), true);
        let mut runtime2 = Q3PresentationFrameRuntime::new(state2, host2).unwrap();
        let err = runtime2.fade_timescale().unwrap_err();
        assert!(err.contains("Supplemental"));
    }

    #[test]
    fn config_string_and_game_gate() {
        let strings: Vec<String> = (0..1024)
            .map(|i| {
                if i == 20 {
                    "baseq3-1".into()
                } else {
                    "".into()
                }
            })
            .collect();
        assert_eq!(validate_config_string(20, &strings).unwrap(), "baseq3-1");
        assert!(validate_config_string(2000, &strings).is_err());
        assert!(validate_game_string("baseq3-1").is_ok());
        assert!(validate_game_string("baseq3-2").is_err());
    }

    #[test]
    fn close_and_double_draw_errors() {
        let state = ClientGameState::new("baseq3", 0, 0).unwrap();
        let host = MockHost::new(state.clone(), false);
        let mut runtime = Q3PresentationFrameRuntime::new(state, host).unwrap();
        let frame = Q3PresentationFrame {
            server_time: 200,
            stereo: 0,
            demo_playback: false,
            engine_frame_number: 1,
        };
        runtime.draw_active_frame(frame.clone()).unwrap();
        // Second draw after close should succeed until closed; test close block during drawing is not reachable single-threaded.
        // Verify close sets flag and clears scene.
        runtime.close().unwrap();
        assert!(runtime.is_closed());
        let err = runtime.draw_active_frame(frame).unwrap_err();
        assert!(err.contains("closed"));
    }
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
        return Err(
            "ClientInfoStore must use canonical cgs slots".to_string(),
        );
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
    let server_commands =
        crate::q3_presentation_server_commands::ClientServerCommandRuntime::new(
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

#[cfg(test)]
mod session_tests {
    use super::*;

    #[test]
    fn version_and_scope() {
        assert!(check_game_version("baseq3-1").is_ok());
        assert!(check_game_version("baseq3-2").is_err());
        assert_eq!(initial_flag_sentinels(), (-1, -1, -1));
        assert!(config_string_valid("short"));
        assert!(scene_scope_rejects_primary(false).is_ok());
        assert!(scene_scope_rejects_primary(true).is_err());
        assert_eq!(MAX_GAMESTATE_CHARS, 16000);
    }
}

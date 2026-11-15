// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot move-state records translated from id Software's
//! `code/botlib/be_ai_move.c` and `code/game/be_ai_move.h`.
//! Port of `bots/behavior/q3/movement-state.ts`.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::math::{vec3, Vec3};
use quake_persistence::save_value::SaveReader;

use crate::behavior::library::libvars::{BotLibVar, BotLibVars};
use crate::behavior::library::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryRestore,
};
use crate::navigation::NavigationEdge;

pub const MAX_MOVE_STATES: usize = 64;
pub const MAX_AVOID_REACH: usize = 1;
pub const MAX_AVOID_SPOTS: usize = 32;

const MOVE_STATE_BYTES: usize = 772;
const AVOID_SPOT_BYTES: usize = 20;

#[repr(i32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotMoveType {
    Walk = 1,
    Crouch = 2,
    Jump = 4,
    Grapple = 8,
    RocketJump = 16,
    BfgJump = 32,
}

#[repr(i32)]
pub enum BotMoveFlag {
    BarrierJump = 1,
    OnGround = 2,
    Swimming = 4,
    AgainstLadder = 8,
    WaterJump = 16,
    Teleported = 32,
    GrapplePull = 64,
    ActiveGrapple = 128,
    GrappleReset = 256,
    Walk = 512,
}

#[repr(i32)]
pub enum BotMoveResultFlag {
    MovementView = 1,
    SwimView = 2,
    Waiting = 4,
    MovementViewSet = 8,
    MovementWeapon = 16,
    OnTopOfObstacle = 32,
    OnTopOfFuncBob = 64,
    OnTopOfElevator = 128,
    BlockedByAvoidSpot = 256,
}

#[repr(i32)]
pub enum BotMoveResultType {
    ElevatorUp = 1,
    WaitForFuncBobbing = 2,
    BadGrapplePath = 4,
    InSolidArea = 8,
}

#[repr(i32)]
pub enum BotAvoidSpotType {
    Clear = 0,
    Always = 1,
    DontBlock = 2,
}

fn f(value: f64) -> f64 {
    value as f32 as f64
}

fn get_i32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> i32 {
    let bytes = memory.bytes(allocation);
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_i32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: i32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn get_f32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> f32 {
    let bytes = memory.bytes(allocation);
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn set_f32(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: f32) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn get_vec3(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> Vec3 {
    vec3(
        get_f32(memory, allocation, offset),
        get_f32(memory, allocation, offset + 4),
        get_f32(memory, allocation, offset + 8),
    )
}

fn set_vec3(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: Vec3) {
    set_f32(memory, allocation, offset, value.x);
    set_f32(memory, allocation, offset + 4, value.y);
    set_f32(memory, allocation, offset + 8, value.z);
}

pub struct BotInitMove {
    pub origin: Vec3,
    pub velocity: Vec3,
    pub view_offset: Vec3,
    pub entity_num: i32,
    pub client: i32,
    pub think_time: f64,
    pub presence_type: i32,
    pub view_angles: Vec3,
    pub or_move_flags: i32,
}

#[derive(Clone)]
pub struct BotMoveResult {
    pub failure: bool,
    pub result_type: i32,
    pub blocked: bool,
    pub block_entity: i32,
    pub travel_type: i32,
    pub flags: i32,
    pub weapon: i32,
    pub move_direction: Vec3,
    pub ideal_view_angles: Vec3,
}

impl Default for BotMoveResult {
    fn default() -> BotMoveResult {
        BotMoveResult::new()
    }
}

impl BotMoveResult {
    pub fn new() -> BotMoveResult {
        BotMoveResult {
            failure: false,
            result_type: 0,
            blocked: false,
            block_entity: 0,
            travel_type: 0,
            flags: 0,
            weapon: 0,
            move_direction: vec3(0.0, 0.0, 0.0),
            ideal_view_angles: vec3(0.0, 0.0, 0.0),
        }
    }
}

pub struct BotAvoidSpot {
    pub origin: Vec3,
    pub radius: f64,
    pub spot_type: i32,
}

/// The source `bot_movestate_t` record, shared with travel execution.
#[derive(Clone)]
pub struct BotMoveState {
    allocation: BotMemoryAllocation,
    memory: Rc<RefCell<BotMemory<'static>>>,
    walk_edge: Option<NavigationEdge>,
}

impl BotMoveState {
    pub fn new(memory: Rc<RefCell<BotMemory<'static>>>) -> BotMoveState {
        let allocation = memory
            .borrow_mut()
            .allocate(MOVE_STATE_BYTES, BlockKind::Heap, true, None)
            .expect("bot move state allocation");
        BotMoveState {
            allocation,
            memory,
            walk_edge: None,
        }
    }

    pub fn bind(
        memory: Rc<RefCell<BotMemory<'static>>>,
        allocation: BotMemoryAllocation,
    ) -> BotMoveState {
        if memory.borrow().bytes(allocation).len() != MOVE_STATE_BYTES {
            panic!("Saved bot move allocation size mismatch");
        }
        BotMoveState {
            allocation,
            memory,
            walk_edge: None,
        }
    }

    pub fn allocation(&self) -> BotMemoryAllocation {
        self.allocation
    }

    pub fn walk_edge(&self) -> Option<&NavigationEdge> {
        self.walk_edge.as_ref()
    }

    pub fn set_walk_edge(&mut self, edge: Option<NavigationEdge>) {
        self.walk_edge = edge;
    }

    pub fn origin(&self) -> Vec3 {
        get_vec3(&self.memory.borrow(), self.allocation, 0)
    }
    pub fn set_origin(&self, value: Vec3) {
        set_vec3(&mut self.memory.borrow_mut(), self.allocation, 0, value);
    }

    pub fn velocity(&self) -> Vec3 {
        get_vec3(&self.memory.borrow(), self.allocation, 12)
    }
    pub fn set_velocity(&self, value: Vec3) {
        set_vec3(&mut self.memory.borrow_mut(), self.allocation, 12, value);
    }

    pub fn view_offset(&self) -> Vec3 {
        get_vec3(&self.memory.borrow(), self.allocation, 24)
    }
    pub fn set_view_offset(&self, value: Vec3) {
        set_vec3(&mut self.memory.borrow_mut(), self.allocation, 24, value);
    }

    pub fn entity_num(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 36)
    }
    pub fn set_entity_num(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 36, value);
    }

    pub fn client(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 40)
    }
    pub fn set_client(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 40, value);
    }

    pub fn think_time(&self) -> f32 {
        get_f32(&self.memory.borrow(), self.allocation, 44)
    }
    pub fn set_think_time(&self, value: f64) {
        set_f32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            44,
            value as f32,
        );
    }

    pub fn presence_type(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 48)
    }
    pub fn set_presence_type(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 48, value);
    }

    pub fn view_angles(&self) -> Vec3 {
        get_vec3(&self.memory.borrow(), self.allocation, 52)
    }
    pub fn set_view_angles(&self, value: Vec3) {
        set_vec3(&mut self.memory.borrow_mut(), self.allocation, 52, value);
    }

    pub fn area(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 64)
    }
    pub fn set_area(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 64, value);
    }

    pub fn last_area(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 68)
    }
    pub fn set_last_area(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 68, value);
    }

    pub fn last_goal_area(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 72)
    }
    pub fn set_last_goal_area(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 72, value);
    }

    pub fn last_reachability(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 76)
    }
    pub fn set_last_reachability(&mut self, value: i32) {
        if value != self.last_reachability() {
            self.walk_edge = None;
        }
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 76, value);
    }

    pub fn last_origin(&self) -> Vec3 {
        get_vec3(&self.memory.borrow(), self.allocation, 80)
    }
    pub fn set_last_origin(&self, value: Vec3) {
        set_vec3(&mut self.memory.borrow_mut(), self.allocation, 80, value);
    }

    pub fn reach_area(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 92)
    }
    pub fn set_reach_area(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 92, value);
    }

    pub fn move_flags(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 96)
    }
    pub fn set_move_flags(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 96, value);
    }

    pub fn jump_reach(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 100)
    }
    pub fn set_jump_reach(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 100, value);
    }

    pub fn grapple_visible_time(&self) -> f32 {
        get_f32(&self.memory.borrow(), self.allocation, 104)
    }
    pub fn set_grapple_visible_time(&self, value: f64) {
        set_f32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            104,
            value as f32,
        );
    }

    pub fn last_grapple_distance(&self) -> f32 {
        get_f32(&self.memory.borrow(), self.allocation, 108)
    }
    pub fn set_last_grapple_distance(&self, value: f64) {
        set_f32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            108,
            value as f32,
        );
    }

    pub fn reachability_time(&self) -> f32 {
        get_f32(&self.memory.borrow(), self.allocation, 112)
    }
    pub fn set_reachability_time(&self, value: f64) {
        set_f32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            112,
            value as f32,
        );
    }

    pub fn avoid_reach(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 116)
    }
    pub fn set_avoid_reach(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 116, value);
    }

    pub fn avoid_reach_times(&self) -> f32 {
        get_f32(&self.memory.borrow(), self.allocation, 120)
    }
    pub fn set_avoid_reach_times(&self, value: f64) {
        set_f32(
            &mut self.memory.borrow_mut(),
            self.allocation,
            120,
            value as f32,
        );
    }

    pub fn avoid_reach_tries(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 124)
    }
    pub fn set_avoid_reach_tries(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 124, value);
    }

    pub fn avoid_spot(&self, index: usize) -> BotAvoidSpot {
        if index >= MAX_AVOID_SPOTS {
            panic!("avoid spot index exceeds its allocation");
        }
        let offset = 128 + index * AVOID_SPOT_BYTES;
        let memory = self.memory.borrow();
        let origin = get_vec3(&memory, self.allocation, offset);
        let radius = get_f32(&memory, self.allocation, offset + 12);
        let spot_type = get_i32(&memory, self.allocation, offset + 16);
        BotAvoidSpot {
            origin,
            radius: radius as f64,
            spot_type,
        }
    }

    pub fn set_avoid_spot(&self, index: usize, spot: &BotAvoidSpot) {
        if index >= MAX_AVOID_SPOTS {
            panic!("avoid spot index exceeds its allocation");
        }
        let offset = 128 + index * AVOID_SPOT_BYTES;
        let mut memory = self.memory.borrow_mut();
        set_vec3(&mut memory, self.allocation, offset, spot.origin);
        set_f32(
            &mut memory,
            self.allocation,
            offset + 12,
            spot.radius as f32,
        );
        set_i32(&mut memory, self.allocation, offset + 16, spot.spot_type);
    }

    pub fn num_avoid_spots(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 768)
    }
    pub fn set_num_avoid_spots(&self, value: i32) {
        set_i32(&mut self.memory.borrow_mut(), self.allocation, 768, value);
    }

    /// Memset of the existing record preserves slot/array ownership.
    pub fn reset(&mut self) {
        self.walk_edge = None;
        let mut guard = self.memory.borrow_mut();
        for slot in guard.bytes_mut(self.allocation).iter_mut() {
            *slot = 0;
        }
    }

    pub fn free(&mut self) {
        let allocation = self.allocation;
        self.memory
            .borrow_mut()
            .free(Some(allocation))
            .expect("bot move state allocation");
    }

    /// i386 source reads `tries[1]`, the adjacent `avoidspots[0].origin.x`
    /// word. Compatibility for that source layout, not defined universal C
    /// behavior.
    pub fn native_reset_last_avoid_probe(&self) -> i32 {
        get_i32(&self.memory.borrow(), self.allocation, 128)
    }
}

pub trait BotMoveStateHost {
    fn time(&self) -> f64;
    fn print(&self, severity: u8, text: &str);
    fn lib_var(&self, name: &str, default_value: &str) -> BotLibVar;
}

pub struct BotMoveStateStore<H: BotMoveStateHost> {
    host: H,
    memory: Rc<RefCell<BotMemory<'static>>>,
    states: Vec<Option<BotMoveState>>,
    pub sv_max_step: Option<BotLibVar>,
    pub sv_max_barrier: Option<BotLibVar>,
    pub sv_gravity: Option<BotLibVar>,
    pub rocket_launcher_index: Option<BotLibVar>,
    pub bfg_index: Option<BotLibVar>,
    pub grapple_index: Option<BotLibVar>,
    pub missile_entity_type: Option<BotLibVar>,
    pub offhand_grapple: Option<BotLibVar>,
    pub grapple_on_command: Option<BotLibVar>,
    pub grapple_off_command: Option<BotLibVar>,
}

impl<H: BotMoveStateHost> BotMoveStateStore<H> {
    pub fn new(host: H) -> BotMoveStateStore<H> {
        BotMoveStateStore::with_memory(
            host,
            Rc::new(RefCell::new(BotMemory::new(
                crate::behavior::library::memory::BotMemoryOptions {
                    host: None,
                    debug: None,
                },
            ))),
        )
    }

    pub fn with_memory(host: H, memory: Rc<RefCell<BotMemory<'static>>>) -> BotMoveStateStore<H> {
        BotMoveStateStore {
            host,
            memory,
            states: (0..=MAX_MOVE_STATES).map(|_| None).collect(),
            sv_max_step: None,
            sv_max_barrier: None,
            sv_gravity: None,
            rocket_launcher_index: None,
            bfg_index: None,
            grapple_index: None,
            missile_entity_type: None,
            offhand_grapple: None,
            grapple_on_command: None,
            grapple_off_command: None,
        }
    }

    pub fn allocate(&mut self) -> i32 {
        for index in 1..=MAX_MOVE_STATES as i32 {
            if self.states[index as usize].is_none() {
                let state = BotMoveState::new(Rc::clone(&self.memory));
                self.states[index as usize] = Some(state);
                return index;
            }
        }
        0
    }

    pub fn from_handle(&self, handle: i32) -> Option<BotMoveState> {
        if handle <= 0 || handle > MAX_MOVE_STATES as i32 {
            self.host
                .print(4, &format!("move state handle {handle} out of range\n"));
            return None;
        }
        match &self.states[handle as usize] {
            Some(state) => Some(state.clone()),
            None => {
                self.host
                    .print(4, &format!("invalid move state {handle}\n"));
                None
            }
        }
    }

    pub fn free(&mut self, handle: i32) {
        if let Some(mut state) = self.from_handle(handle) {
            state.free();
            self.states[handle as usize] = None;
        }
    }

    pub fn initialize(&mut self, handle: i32, input: &BotInitMove) {
        let Some(state) = self.from_handle(handle) else {
            return;
        };
        if input.or_move_flags & (BotMoveFlag::Teleported as i32) != 0 {
            if let Some(existing) = &mut self.states[handle as usize] {
                existing.set_walk_edge(None);
            }
        }
        state.set_origin(vec3(input.origin.x, input.origin.y, input.origin.z));
        state.set_velocity(vec3(input.velocity.x, input.velocity.y, input.velocity.z));
        state.set_view_offset(vec3(
            input.view_offset.x,
            input.view_offset.y,
            input.view_offset.z,
        ));
        state.set_entity_num(input.entity_num);
        state.set_client(input.client);
        state.set_think_time(f(input.think_time));
        state.set_presence_type(input.presence_type);
        state.set_view_angles(vec3(
            input.view_angles.x,
            input.view_angles.y,
            input.view_angles.z,
        ));
        let mask = (BotMoveFlag::OnGround as i32)
            | (BotMoveFlag::Teleported as i32)
            | (BotMoveFlag::WaterJump as i32)
            | (BotMoveFlag::Walk as i32)
            | (BotMoveFlag::GrapplePull as i32);
        state.set_move_flags((state.move_flags() & !mask) | (input.or_move_flags & mask));
    }

    pub fn reset(&mut self, handle: i32) {
        if (1..=MAX_MOVE_STATES as i32).contains(&handle) {
            if let Some(existing) = &mut self.states[handle as usize] {
                existing.reset();
                return;
            }
        }
        let _ = self.from_handle(handle);
    }

    pub fn reset_avoid_reach(&mut self, handle: i32) {
        if let Some(state) = self.from_handle(handle) {
            state.set_avoid_reach(0);
            state.set_avoid_reach_times(0.0);
            state.set_avoid_reach_tries(0);
        }
    }

    pub fn reset_last_avoid_reach(&mut self, handle: i32) {
        if let Some(state) = self.from_handle(handle) {
            if state.avoid_reach_times() > 0.0 {
                state.set_avoid_reach_times(0.0);
                if state.native_reset_last_avoid_probe() > 0 {
                    state.set_avoid_reach_tries(state.avoid_reach_tries() - 1);
                }
            }
        }
    }

    pub fn add_to_avoid_reach(&self, state: &BotMoveState, number: i32, avoid_time: f64) {
        let avoid_time = f(avoid_time);
        let now = f(self.host.time());
        if state.avoid_reach() == number {
            if state.avoid_reach_times() as f64 > now {
                state.set_avoid_reach_tries(state.avoid_reach_tries() + 1);
            } else {
                state.set_avoid_reach_tries(1);
            }
            state.set_avoid_reach_times(f(now + avoid_time));
            return;
        }
        if (state.avoid_reach_times() as f64) < now {
            state.set_avoid_reach(number);
            state.set_avoid_reach_times(f(now + avoid_time));
            state.set_avoid_reach_tries(1);
        }
    }

    pub fn add_avoid_spot(&mut self, handle: i32, origin: Vec3, radius: f64, spot_type: i32) {
        let Some(state) = self.from_handle(handle) else {
            return;
        };
        if spot_type == BotAvoidSpotType::Clear as i32 {
            state.set_num_avoid_spots(0);
            return;
        }
        if state.num_avoid_spots() >= MAX_AVOID_SPOTS as i32 {
            return;
        }
        state.set_avoid_spot(
            state.num_avoid_spots() as usize,
            &BotAvoidSpot {
                origin: vec3(origin.x, origin.y, origin.z),
                radius: f(radius),
                spot_type,
            },
        );
        state.set_num_avoid_spots(state.num_avoid_spots() + 1);
    }

    pub fn setup(&mut self) -> i32 {
        self.sv_max_step = Some(self.host.lib_var("sv_step", "18"));
        self.sv_max_barrier = Some(self.host.lib_var("sv_maxbarrier", "32"));
        self.sv_gravity = Some(self.host.lib_var("sv_gravity", "800"));
        self.rocket_launcher_index = Some(self.host.lib_var("weapindex_rocketlauncher", "5"));
        self.bfg_index = Some(self.host.lib_var("weapindex_bfg10k", "9"));
        self.grapple_index = Some(self.host.lib_var("weapindex_grapple", "10"));
        self.missile_entity_type = Some(self.host.lib_var("entitytypemissile", "3"));
        self.offhand_grapple = Some(self.host.lib_var("offhandgrapple", "0"));
        self.grapple_on_command = Some(self.host.lib_var("cmd_grappleon", "grappleon"));
        self.grapple_off_command = Some(self.host.lib_var("cmd_grappleoff", "grappleoff"));
        0
    }

    pub fn shutdown(&mut self) {
        for handle in 1..=MAX_MOVE_STATES as i32 {
            if let Some(mut state) = self.states[handle as usize].take() {
                state.free();
            }
        }
    }

    pub fn memory_capture(&self) -> Result<BotMemoryCapture, String> {
        self.memory.borrow().checkpoint()
    }

    pub fn memory_restore(
        &mut self,
        image: &crate::behavior::library::memory::BotMemoryCheckpoint,
    ) -> Result<BotMemoryRestore, String> {
        self.memory.borrow_mut().restore(image)
    }

    pub fn checkpoint(
        &self,
        memory: &BotMemoryCapture,
        variables: &BotLibVars<'_>,
    ) -> serde_json::Value {
        let reference = |variable: &Option<BotLibVar>| -> serde_json::Value {
            match variable {
                None => serde_json::Value::Null,
                Some(variable) => serde_json::json!(variables
                    .reference(variable)
                    .expect("move variable reference")),
            }
        };
        serde_json::json!({
            "states": self
                .states
                .iter()
                .map(|state| match state {
                    None => serde_json::Value::Null,
                    Some(state) => serde_json::json!({
                        "allocation": memory.reference(state.allocation()).expect("move state ref"),
                        "walkEdge": state.walk_edge().map(|edge| edge.id),
                    }),
                })
                .collect::<Vec<_>>(),
            "variables": {
                "svMaxStep": reference(&self.sv_max_step),
                "svMaxBarrier": reference(&self.sv_max_barrier),
                "svGravity": reference(&self.sv_gravity),
                "rocketLauncherIndex": reference(&self.rocket_launcher_index),
                "bfgIndex": reference(&self.bfg_index),
                "grappleIndex": reference(&self.grapple_index),
                "missileEntityType": reference(&self.missile_entity_type),
                "offhandGrapple": reference(&self.offhand_grapple),
                "grappleOnCommand": reference(&self.grapple_on_command),
                "grappleOffCommand": reference(&self.grapple_off_command),
            },
        })
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        memory: &BotMemoryRestore,
        variables: &BotLibVars<'_>,
        edge: &dyn Fn(i32, u32) -> Option<NavigationEdge>,
    ) -> Result<(), String> {
        let reader = SaveReader::with_path(value, "bot.movement");
        let states_reader = reader.field("states").map_err(|e| e.to_string())?;
        let states = states_reader
            .list(|entry| {
                entry.nullable(|state| {
                    Ok((
                        state.field("allocation")?.integer(0)?,
                        state.field("walkEdge")?.nullable(|edge| edge.integer(0))?,
                    ))
                })
            })
            .map_err(|e| e.to_string())?;
        let variables_reader = reader.field("variables").map_err(|e| e.to_string())?;
        let variable = |name: &str| -> Result<Option<u32>, String> {
            variables_reader
                .field(name)
                .and_then(|entry| entry.nullable(|pointer| pointer.integer(1)))
                .map(|pointer| pointer.map(|id| id as u32))
                .map_err(|e| e.to_string())
        };
        let saved_variables = SavedMoveVariables {
            sv_max_step: variable("svMaxStep")?,
            sv_max_barrier: variable("svMaxBarrier")?,
            sv_gravity: variable("svGravity")?,
            rocket_launcher_index: variable("rocketLauncherIndex")?,
            bfg_index: variable("bfgIndex")?,
            grapple_index: variable("grappleIndex")?,
            missile_entity_type: variable("missileEntityType")?,
            offhand_grapple: variable("offhandGrapple")?,
            grapple_on_command: variable("grappleOnCommand")?,
            grapple_off_command: variable("grappleOffCommand")?,
        };
        if self.states.iter().any(|state| state.is_some())
            || states.len() != MAX_MOVE_STATES + 1
            || states[0].is_some()
        {
            return Err("Invalid bot move state restoration".to_string());
        }
        let mut restored: Vec<Option<BotMoveState>> = Vec::new();
        for saved in &states {
            match saved {
                None => restored.push(None),
                Some((allocation_ref, walk_edge)) => {
                    let mut state = BotMoveState::bind(
                        Rc::clone(&self.memory),
                        memory.allocation(*allocation_ref as usize)?,
                    );
                    if let Some(edge_id) = walk_edge {
                        let resolved = edge(state.client(), *edge_id as u32).ok_or_else(|| {
                            "Saved bot movement references an unknown navigation edge".to_string()
                        })?;
                        state.set_walk_edge(Some(resolved));
                    }
                    restored.push(Some(state));
                }
            }
        }
        let resolve = |pointer: &Option<u32>| -> Option<BotLibVar> {
            pointer.map(|pointer| variables.resolve(pointer))
        };
        self.states = restored;
        self.sv_max_step = resolve(&saved_variables.sv_max_step);
        self.sv_max_barrier = resolve(&saved_variables.sv_max_barrier);
        self.sv_gravity = resolve(&saved_variables.sv_gravity);
        self.rocket_launcher_index = resolve(&saved_variables.rocket_launcher_index);
        self.bfg_index = resolve(&saved_variables.bfg_index);
        self.grapple_index = resolve(&saved_variables.grapple_index);
        self.missile_entity_type = resolve(&saved_variables.missile_entity_type);
        self.offhand_grapple = resolve(&saved_variables.offhand_grapple);
        self.grapple_on_command = resolve(&saved_variables.grapple_on_command);
        self.grapple_off_command = resolve(&saved_variables.grapple_off_command);
        Ok(())
    }
}

#[cfg(test)]
mod tests;

struct SavedMoveVariables {
    sv_max_step: Option<u32>,
    sv_max_barrier: Option<u32>,
    sv_gravity: Option<u32>,
    rocket_launcher_index: Option<u32>,
    bfg_index: Option<u32>,
    grapple_index: Option<u32>,
    missile_entity_type: Option<u32>,
    offhand_grapple: Option<u32>,
    grapple_on_command: Option<u32>,
    grapple_off_command: Option<u32>,
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Elementary bot actions translated from id Software's
//! `botlib/be_ea.c`, `game/be_ea.h` and `game/botlib.h`.
//! Port of `bots/behavior/library/actions.ts`.

use std::rc::Rc;

use quake_contracts::math::Vec3;

use super::call_steps::{finish_calls, CallSteps};
use super::memory::{
    BlockKind, BotMemory, BotMemoryAllocation, BotMemoryCapture, BotMemoryCheckpoint,
    BotMemoryRestore,
};
use super::SharedOrBorrowed;
use quake_persistence::save_value::SaveReader;

const BOT_INPUT_BYTES: usize = 40;
const MAX_USER_MOVE: f32 = 400.0;
const VA_BUFFER_SIZE: usize = 32_000;
const JUMPED_LAST_FRAME: i32 = 0x0000_0080;

pub mod flags {
    pub const ATTACK: i32 = 0x0000001;
    pub const USE: i32 = 0x0000002;
    pub const RESPAWN: i32 = 0x0000008;
    pub const JUMP: i32 = 0x0000010;
    pub const MOVE_UP: i32 = 0x0000020;
    pub const CROUCH: i32 = 0x0000080;
    pub const MOVE_DOWN: i32 = 0x0000100;
    pub const MOVE_FORWARD: i32 = 0x0000200;
    pub const MOVE_BACK: i32 = 0x0000800;
    pub const MOVE_LEFT: i32 = 0x0001000;
    pub const MOVE_RIGHT: i32 = 0x0002000;
    pub const DELAYED_JUMP: i32 = 0x0008000;
    pub const TALK: i32 = 0x0010000;
    pub const GESTURE: i32 = 0x0020000;
    pub const WALK: i32 = 0x0080000;
    pub const AFFIRMATIVE: i32 = 0x0100000;
    pub const NEGATIVE: i32 = 0x0200000;
    pub const GET_FLAG: i32 = 0x0800000;
    pub const GUARD_BASE: i32 = 0x1000000;
    pub const PATROL: i32 = 0x2000000;
    pub const FOLLOW_ME: i32 = 0x8000000;
}

/// One `bot_input_t` record (read snapshot).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BotInput {
    pub think_time: f32,
    pub direction: Vec3,
    pub speed: f32,
    pub view_angles: Vec3,
    pub action_flags: i32,
    pub weapon: i32,
}

/// Host command sink; returns shared call bodies.
pub trait BotActionHost {
    fn client_command(&self, client: usize, command: &str) -> CallSteps<()>;
}

fn view_get_f32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> f32 {
    let bytes = memory.bytes(allocation);
    f32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn view_set_f32(
    memory: &mut BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    value: f32,
) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn view_get_i32(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> i32 {
    let bytes = memory.bytes(allocation);
    i32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn view_set_i32(
    memory: &mut BotMemory,
    allocation: BotMemoryAllocation,
    offset: usize,
    value: i32,
) {
    memory.bytes_mut(allocation)[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn source_int(value: i32, name: &str) -> i32 {
    let cast = value;
    let _ = name;
    cast
}

fn byte_cstring(value: &str, name: &str) -> String {
    let visible = match value.find('\0') {
        Some(index) => &value[..index],
        None => value,
    };
    for character in visible.chars() {
        if character as u32 > 0xff {
            panic!("{name} must contain byte-valued code units");
        }
    }
    visible.to_string()
}

fn va_command(prefix: &str, value: &str, name: &str) -> String {
    let command = format!("{prefix}{}", byte_cstring(value, name));
    if command.len() >= VA_BUFFER_SIZE {
        panic!("{name} exceeds the 32000-byte botlib va buffer");
    }
    command
}

/// Per-instance storage for `be_ea.c`'s accumulated `bot_input_t` records.
pub struct BotActionBuffer<'a> {
    host: SharedOrBorrowed<'a, dyn BotActionHost + 'a>,
    memory: BotMemory<'a>,
    inputs: Option<BotMemoryAllocation>,
    client_capacity: usize,
}

impl<'a> BotActionBuffer<'a> {
    pub fn new(
        max_clients: Option<i32>,
        host: &'a dyn BotActionHost,
        memory: BotMemory<'a>,
    ) -> BotActionBuffer<'a> {
        Self::with_host(max_clients, SharedOrBorrowed::Borrowed(host), memory)
    }

    /// Constructs a `BotActionBuffer` owning a shared `Rc<dyn BotActionHost>`
    /// so compositions drop cleanly without leaking.
    pub fn with_shared_host(
        max_clients: Option<i32>,
        host: Rc<dyn BotActionHost + 'a>,
        memory: BotMemory<'a>,
    ) -> BotActionBuffer<'a> {
        Self::with_host(max_clients, SharedOrBorrowed::Shared(host), memory)
    }

    fn with_host(
        max_clients: Option<i32>,
        host: SharedOrBorrowed<'a, dyn BotActionHost + 'a>,
        memory: BotMemory<'a>,
    ) -> BotActionBuffer<'a> {
        let mut buffer = BotActionBuffer {
            host,
            memory,
            inputs: None,
            client_capacity: 0,
        };
        if let Some(max_clients) = max_clients {
            buffer.setup(max_clients);
        }
        buffer
    }

    pub fn max_clients(&self) -> usize {
        self.client_capacity
    }

    pub fn checkpoint(&self, memory: &BotMemoryCapture) -> (usize, Option<usize>) {
        let allocation = self
            .inputs
            .map(|allocation| memory.reference(allocation).expect("action allocation ref"));
        (self.client_capacity, allocation)
    }

    pub fn restore(
        &mut self,
        value: &serde_json::Value,
        restore: &BotMemoryRestore,
    ) -> Result<(), String> {
        if self.inputs.is_some() {
            return Err("Invalid bot action restoration".to_string());
        }
        let reader = SaveReader::with_path(value, "bot.actions");
        let capacity = reader.field("capacity").map_err(|e| e.to_string())?;
        let capacity_value = capacity.integer(0).map_err(|e| e.to_string())?;
        let allocation_field = reader.field("allocation").map_err(|e| e.to_string())?;
        let saved = allocation_field
            .nullable(|cell| cell.integer(0))
            .map_err(|e| e.to_string())?;
        if capacity_value < 0 {
            return Err("Invalid bot action restoration".to_string());
        }
        let allocation = match saved {
            None => None,
            Some(reference) => Some(restore.allocation(reference as usize)?),
        };
        if let Some(allocation) = allocation {
            if self.memory.bytes(allocation).len() != capacity_value as usize * BOT_INPUT_BYTES {
                return Err("Saved bot action allocation size mismatch".to_string());
            }
        }
        self.client_capacity = capacity_value as usize;
        self.inputs = allocation;
        Ok(())
    }

    pub fn setup(&mut self, max_clients: i32) {
        if max_clients < 0
            || (max_clients as usize)
                .checked_mul(BOT_INPUT_BYTES)
                .map(|v| v > 0x7fff_ffff)
                .unwrap_or(true)
        {
            panic!(
                "bot action maxClients {max_clients} exceeds the source signed allocation range"
            );
        }
        let allocation = self
            .memory
            .allocate(
                max_clients as usize * BOT_INPUT_BYTES,
                BlockKind::Hunk,
                true,
                None,
            )
            .expect("bot action allocation");
        self.inputs = Some(allocation);
        self.client_capacity = max_clients as usize;
    }

    pub fn memory_capture(&self) -> Result<BotMemoryCapture, String> {
        self.memory.checkpoint()
    }

    pub fn memory_restore(
        &mut self,
        image: &BotMemoryCheckpoint,
    ) -> Result<BotMemoryRestore, String> {
        self.memory.restore(image)
    }

    pub fn shutdown(&mut self) {
        if let Some(allocation) = self.inputs.take() {
            let _ = self.memory.free(Some(allocation));
        }
    }

    pub fn dispose_resources(&mut self) {
        self.inputs = None;
    }

    fn input_offset(&self, client: usize) -> usize {
        if self.inputs.is_none() {
            panic!("bot action input allocation has been shut down");
        }
        if client >= self.client_capacity {
            panic!(
                "bot action client {client} outside 0..{}",
                self.client_capacity.wrapping_sub(1)
            );
        }
        let _ = self.inputs.unwrap();
        client * BOT_INPUT_BYTES
    }

    fn allocation(&self) -> BotMemoryAllocation {
        self.inputs
            .expect("bot action input allocation has been shut down")
    }

    fn add_flag(&mut self, client: usize, flag: i32) {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        let current = view_get_i32(&self.memory, allocation, offset + 32);
        view_set_i32(&mut self.memory, allocation, offset + 32, current | flag);
    }

    pub fn say(&mut self, client: usize, text: &str) {
        self.command_body(client, va_command("say ", text, "bot say text"));
    }

    pub fn say_team(&mut self, client: usize, text: &str) {
        self.command_body(client, va_command("say_team ", text, "bot team say text"));
    }

    pub fn tell(&mut self, client: usize, recipient: usize, text: &str) {
        let target = source_int(recipient as i32, "bot tell recipient");
        self.command_body(
            client,
            va_command(&format!("tell {target}, "), text, "bot tell text"),
        );
    }

    pub fn use_item(&mut self, client: usize, item: &str) {
        self.command_body(client, va_command("use ", item, "bot item name"));
    }

    pub fn drop_item(&mut self, client: usize, item: &str) {
        self.command_body(client, va_command("drop ", item, "bot item name"));
    }

    pub fn use_inventory(&mut self, client: usize, inventory: &str) {
        self.command_body(
            client,
            va_command("invuse ", inventory, "bot inventory name"),
        );
    }

    pub fn drop_inventory(&mut self, client: usize, inventory: &str) {
        self.command_body(
            client,
            va_command("invdrop ", inventory, "bot inventory name"),
        );
    }

    pub fn command(&mut self, client: usize, command: &str) {
        self.command_body(client, byte_cstring(command, "bot client command"));
    }

    fn command_body(&self, client: usize, command: String) {
        finish_calls(self.host.client_command(client, &command));
    }

    pub fn gesture(&mut self, client: usize) {
        self.add_flag(client, flags::GESTURE);
    }

    pub fn talk(&mut self, client: usize) {
        self.add_flag(client, flags::TALK);
    }

    pub fn attack(&mut self, client: usize) {
        self.add_flag(client, flags::ATTACK);
    }

    pub fn use_flag(&mut self, client: usize) {
        self.add_flag(client, flags::USE);
    }

    pub fn respawn(&mut self, client: usize) {
        self.add_flag(client, flags::RESPAWN);
    }

    pub fn crouch(&mut self, client: usize) {
        self.add_flag(client, flags::CROUCH);
    }

    pub fn walk(&mut self, client: usize) {
        self.add_flag(client, flags::WALK);
    }

    pub fn move_up(&mut self, client: usize) {
        self.add_flag(client, flags::MOVE_UP);
    }

    pub fn move_down(&mut self, client: usize) {
        self.add_flag(client, flags::MOVE_DOWN);
    }

    pub fn move_forward(&mut self, client: usize) {
        self.add_flag(client, flags::MOVE_FORWARD);
    }

    pub fn move_back(&mut self, client: usize) {
        self.add_flag(client, flags::MOVE_BACK);
    }

    pub fn move_left(&mut self, client: usize) {
        self.add_flag(client, flags::MOVE_LEFT);
    }

    pub fn move_right(&mut self, client: usize) {
        self.add_flag(client, flags::MOVE_RIGHT);
    }

    pub fn action(&mut self, client: usize, action_flags: i32) {
        let angle = source_int(action_flags, "bot action flags");
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        let current = view_get_i32(&self.memory, allocation, offset + 32);
        view_set_i32(&mut self.memory, allocation, offset + 32, current | angle);
    }

    pub fn select_weapon(&mut self, client: usize, weapon: i32) {
        let weapon = source_int(weapon, "bot weapon");
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        view_set_i32(&mut self.memory, allocation, offset + 36, weapon);
    }

    pub fn jump(&mut self, client: usize) {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        let current = view_get_i32(&self.memory, allocation, offset + 32);
        if current & JUMPED_LAST_FRAME != 0 {
            view_set_i32(
                &mut self.memory,
                allocation,
                offset + 32,
                current & !flags::JUMP,
            );
        } else {
            view_set_i32(
                &mut self.memory,
                allocation,
                offset + 32,
                current | flags::JUMP,
            );
        }
    }

    pub fn delayed_jump(&mut self, client: usize) {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        let current = view_get_i32(&self.memory, allocation, offset + 32);
        if current & JUMPED_LAST_FRAME != 0 {
            view_set_i32(
                &mut self.memory,
                allocation,
                offset + 32,
                current & !flags::DELAYED_JUMP,
            );
        } else {
            view_set_i32(
                &mut self.memory,
                allocation,
                offset + 32,
                current | flags::DELAYED_JUMP,
            );
        }
    }

    pub fn r#move(&mut self, client: usize, direction: Vec3, speed: f32) {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        set_vec3(self.memory_mut(), allocation, offset + 4, direction);
        let stored = speed.clamp(-MAX_USER_MOVE, MAX_USER_MOVE);
        view_set_f32(self.memory_mut(), allocation, offset + 16, stored);
    }

    pub fn view(&mut self, client: usize, view_angles: Vec3) {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        set_vec3(self.memory_mut(), allocation, offset + 20, view_angles);
    }

    /// The active source body is empty; retain it as an explicit no-op.
    pub fn end_regular(&mut self, _client: usize, _think_time: f32) {}

    pub fn get_input(&mut self, client: usize, think_time: f32) -> BotInput {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        view_set_f32(self.memory_mut(), allocation, offset, think_time);
        let memory = self.memory_ref();
        BotInput {
            think_time: view_get_f32(memory, allocation, offset),
            direction: get_vec3(memory, allocation, offset + 4),
            speed: view_get_f32(memory, allocation, offset + 16),
            view_angles: get_vec3(memory, allocation, offset + 20),
            action_flags: view_get_i32(memory, allocation, offset + 32),
            weapon: view_get_i32(memory, allocation, offset + 36),
        }
    }

    /// `EA_GetInput`'s reached memcpy source, after the source thinktime store.
    pub fn get_input_bytes(&mut self, client: usize, think_time: f32) -> Vec<u8> {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        view_set_f32(self.memory_mut(), allocation, offset, think_time);
        self.memory_ref().bytes(allocation)[offset..offset + BOT_INPUT_BYTES].to_vec()
    }

    pub fn reset_input(&mut self, client: usize) {
        let offset = self.input_offset(client);
        let allocation = self.allocation();
        let current = view_get_i32(self.memory_ref(), allocation, offset + 32);
        view_set_i32(
            self.memory_mut(),
            allocation,
            offset + 32,
            current & !JUMPED_LAST_FRAME,
        );
        view_set_f32(self.memory_mut(), allocation, offset, 0.0);
        set_vec3(self.memory_mut(), allocation, offset + 4, Vec3::default());
        view_set_f32(self.memory_mut(), allocation, offset + 16, 0.0);
        let current = view_get_i32(self.memory_ref(), allocation, offset + 32);
        let jumped = current & flags::JUMP != 0;
        view_set_i32(
            self.memory_mut(),
            allocation,
            offset + 32,
            if jumped { JUMPED_LAST_FRAME } else { 0 },
        );
    }

    fn memory_mut(&mut self) -> &mut BotMemory<'a> {
        &mut self.memory
    }

    fn memory_ref(&self) -> &BotMemory<'a> {
        &self.memory
    }
}

fn get_vec3(memory: &BotMemory, allocation: BotMemoryAllocation, offset: usize) -> Vec3 {
    Vec3 {
        x: view_get_f32(memory, allocation, offset),
        y: view_get_f32(memory, allocation, offset + 4),
        z: view_get_f32(memory, allocation, offset + 8),
    }
}

fn set_vec3(memory: &mut BotMemory, allocation: BotMemoryAllocation, offset: usize, value: Vec3) {
    view_set_f32(memory, allocation, offset, value.x);
    view_set_f32(memory, allocation, offset + 4, value.y);
    view_set_f32(memory, allocation, offset + 8, value.z);
}

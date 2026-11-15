// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 source runtime binding. Port of `bots/behavior/q3/source-game.ts`.
//!
//! The Rust port is staged: no `Q3SourceRuntime` exists yet, so
//! `Q3BotGame` adapts an injected `SourceBotGame` provider rather
//! than reading engine globals.

use std::cell::RefCell;
use std::rc::Rc;

use quake_contracts::math::Vec3;

use super::game_host::{BotObservedEntity, BotObservedPlayer, ServerTraceResult, SourceBotGame};

fn zero_vec() -> Vec3 {
    Vec3 {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    }
}

/// Detached provider mirroring `Q3SourceRuntime` reads that
/// `source-game.ts` leans on: pool, world, clock, random.
pub trait SourceGameRuntime {
    fn game_type(&self) -> i32;
    fn max_clients(&self) -> usize;
    fn entity_count(&self) -> usize;
    fn point_contents(&self, point: Vec3, pass_entity: i32) -> i32;
    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult;
    fn random(&self) -> i64;
    fn crandom(&self) -> f64;
    fn clock_ms(&self) -> f64;
    fn observable(&self, number: usize) -> bool;
    fn entity(&self, number: usize) -> BotObservedEntity;
    fn model_index(&self, name: &str) -> i32;
    fn choose_team(&self, client: usize) -> i32;
    fn activate_bot(&self, client: usize);
    fn client_userinfo_changed(&self, client: usize);
    fn client_connect(&self, client: usize, first_time: bool, is_bot: bool) -> Option<String>;
    fn client_begin(&self, client: usize);
}

pub struct Q3BotGame<R: SourceGameRuntime> {
    runtime: Rc<RefCell<R>>,
    insert_console: Rc<dyn Fn(String)>,
}

impl<R: SourceGameRuntime> Q3BotGame<R> {
    pub fn new(runtime: R, insert_console: Rc<dyn Fn(String)>) -> Self {
        Q3BotGame {
            runtime: Rc::new(RefCell::new(runtime)),
            insert_console,
        }
    }
}

impl<R: SourceGameRuntime> SourceBotGame for Q3BotGame<R> {
    fn pickups(&self) -> Option<Box<dyn super::game_host::BotPickupObservations>> {
        None
    }
    fn product(&self) -> &'static str {
        "baseq3"
    }
    fn game_type(&self) -> i32 {
        self.runtime.borrow().game_type()
    }
    fn max_clients(&self) -> usize {
        self.runtime.borrow().max_clients()
    }
    fn entity_count(&self) -> usize {
        self.runtime.borrow().entity_count()
    }
    fn point_contents(&self, point: Vec3, pass_entity: i32) -> i32 {
        self.runtime.borrow().point_contents(point, pass_entity)
    }
    fn trace(&self, start: Vec3, end: Vec3, pass_entity: i32, mask: i32) -> ServerTraceResult {
        self.runtime.borrow().trace(start, end, pass_entity, mask)
    }
    fn random(&self) -> i64 {
        self.runtime.borrow().random()
    }
    fn crandom(&self) -> f64 {
        self.runtime.borrow().crandom()
    }
    fn time_ms(&self) -> f64 {
        self.runtime.borrow().clock_ms()
    }
    fn memory(&self) -> usize {
        0
    }
    fn knowledge(&self) -> bool {
        true
    }
    fn observable(&self, number: usize) -> bool {
        self.runtime.borrow().observable(number)
    }
    fn entity(&self, number: usize) -> BotObservedEntity {
        self.runtime.borrow().entity(number)
    }
    fn model_index(&self, name: &str) -> i32 {
        self.runtime.borrow().model_index(name)
    }
    fn choose_team(&self, client: usize) -> i32 {
        self.runtime.borrow().choose_team(client)
    }
    fn activate_bot(&self, client: usize) {
        self.runtime.borrow().activate_bot(client)
    }
    fn exit_level(&self) {}
    fn reset_podium_players(&self) {}
    fn client_userinfo_changed(&self, client: usize) {
        self.runtime.borrow().client_userinfo_changed(client)
    }
    fn client_connect(&self, client: usize, first_time: bool, is_bot: bool) -> Option<String> {
        self.runtime
            .borrow()
            .client_connect(client, first_time, is_bot)
    }
    fn client_begin(&self, client: usize) {
        self.runtime.borrow().client_begin(client)
    }
}

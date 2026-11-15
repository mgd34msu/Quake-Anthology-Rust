// SPDX-License-Identifier: GPL-2.0-or-later
//! Rerelease behavior profile. Port of
//! `bots/behavior/rerelease/profile.ts`: one admitted actor's
//! behavior only, composing the seeded RNG, the brain, the
//! pre/post think hooks, and the delayed chat queue.

use super::rng::Xorshift32;
use super::world::BotUsercmd;

pub type RereleaseSource = &'static str;
pub type RereleaseThinkCallback = &'static str;

pub trait RereleaseOrders {
    fn request_move_to_point(&mut self, point: (f64, f64, f64));
    fn request_follow_entity(&mut self, entity: i32, origin: (f64, f64, f64));
    fn clear_explicit_goal(&mut self);
    fn goal_status(&self) -> i32;
}

pub trait RereleaseCallbacks {
    /// The session's clock; this behavior never advances it.
    fn time(&self) -> f64;
    /// Original shipped hooks are empty; selected source mods may provide these named callbacks.
    fn pre_think(&mut self, name: RereleaseThinkCallback, orders: &mut dyn RereleaseOrders);
    fn post_think(&mut self, name: RereleaseThinkCallback, command: &BotUsercmd);
    fn chat(&mut self, event: &BotChatEvent);
    /// Resolves the selected arsenal, then invokes its existing weapon selection callback.
    fn select_weapon(&mut self, weapon_number: i32);
    fn weapon_impulse(&mut self, weapon_number: i32) -> i32;
    fn human_teammate_near(&self) -> bool;
}

#[derive(Clone, Debug)]
pub struct BotChatEvent {
    pub locstring: String,
    pub kind: String,
    pub delay_ms: f64,
    pub team_only: bool,
}

/// The brain half behind the profile (`BotBrain` in TS).
pub trait BrainHost {
    fn think(&mut self, world: &dyn super::world::BotWorld) -> BotUsercmd;
    fn set_objective_goal(&mut self, point: Option<(f64, f64, f64)>);
    fn request_move_to_point(&mut self, point: (f64, f64, f64));
    fn request_follow_entity(&mut self, entity: i32, origin: (f64, f64, f64));
    fn clear_explicit_goal(&mut self);
    fn goal_status(&self) -> i32;
    fn reset_for_level(&mut self);
    fn set_game_mode(&mut self, mode: i32);
    fn checkpoint(&self) -> serde_json::Value;
    fn restore(&mut self, checkpoint: &serde_json::Value);
}

struct PendingChat {
    time: f64,
    event: BotChatEvent,
}

pub struct RereleaseBotBehavior<B: BrainHost, C: RereleaseCallbacks> {
    pub brain: B,
    pub random: Xorshift32,
    callbacks: C,
    source: RereleaseSource,
    definition: String,
    pending_chats: Vec<PendingChat>,
}

impl<B: BrainHost, C: RereleaseCallbacks + Default> RereleaseBotBehavior<B, C> {
    pub fn new(
        brain: B,
        callbacks: C,
        source: RereleaseSource,
        definition: &str,
        seed: i32,
    ) -> Self {
        RereleaseBotBehavior {
            brain,
            random: Xorshift32::new(seed),
            callbacks,
            source,
            definition: definition.to_string(),
            pending_chats: Vec::new(),
        }
    }

    /// Brain chat sink: the brain emits events; the profile stamps
    /// them with delay and drains by clock.
    pub fn push_chat(&mut self, event: BotChatEvent) {
        let time = self.callbacks.time() + event.delay_ms / 1000.0;
        self.pending_chats.push(PendingChat { time, event });
    }

    pub fn think(&mut self, world: &dyn super::world::BotWorld) -> BotUsercmd {
        let pre = if self.source == "q1-rerelease" {
            "Bot_PreThink"
        } else {
            "Bot_BeginFrame"
        };
        // Callbacks borrow the orders half; split the behavior so
        // both mutables coexist for the pre hook.
        let mut callbacks = std::mem::replace(&mut self.callbacks, dummy_callbacks::<C>());
        callbacks.pre_think(pre, &mut *self as &mut dyn RereleaseOrders);
        let command = self.brain.think(world);
        let post = if self.source == "q1-rerelease" {
            "Bot_PostThink"
        } else {
            "Bot_EndFrame"
        };
        callbacks.post_think(post, &command);
        let now = callbacks.time();
        let ready: Vec<BotChatEvent> = self
            .pending_chats
            .iter()
            .filter(|entry| entry.time <= now)
            .map(|entry| entry.event.clone())
            .collect();
        self.pending_chats.retain(|entry| entry.time > now);
        for event in &ready {
            callbacks.chat(event);
        }
        self.callbacks = callbacks;
        command
    }

    pub fn set_objective_goal(&mut self, point: Option<(f64, f64, f64)>) {
        self.brain.set_objective_goal(point);
    }

    pub fn reset_for_level(&mut self, mode: i32) {
        self.brain.reset_for_level();
        self.brain.set_game_mode(mode);
        self.pending_chats = Vec::new();
    }

    pub fn checkpoint(&self) -> serde_json::Value {
        serde_json::json!({
            "version": 1,
            "source": self.source,
            "definition": self.definition,
            "rng": self.random.peek(),
            "brain": self.brain.checkpoint(),
            "pendingChats": self
                .pending_chats
                .iter()
                .map(|entry| serde_json::json!({
                    "time": entry.time,
                    "event": chat_event_json(&entry.event),
                }))
                .collect::<Vec<_>>(),
        })
    }

    pub fn restore(&mut self, checkpoint: &serde_json::Value) -> Result<(), String> {
        use quake_persistence::save_value::SaveReader;
        let err = |e: quake_persistence::save_value::SaveFormatError| e.to_string();
        let reader = SaveReader::with_path(checkpoint, "rerelease-behavior");
        let version = reader
            .field("version")
            .map_err(err.clone())?
            .integer(1)
            .map_err(err.clone())?;
        let source = reader
            .field("source")
            .map_err(err.clone())?
            .string()
            .map_err(err.clone())?;
        let definition = reader
            .field("definition")
            .map_err(err.clone())?
            .string()
            .map_err(err.clone())?;
        if version != 1 || source != self.source || definition != self.definition {
            return Err(
                "Rerelease behavior checkpoint belongs to another mounted source definition"
                    .to_string(),
            );
        }
        let brain = reader.field("brain").map_err(err.clone())?;
        self.brain
            .restore(brain.raw().ok_or_else(|| err_value(err.clone(), "brain"))?);
        let rng = reader
            .field("rng")
            .map_err(err.clone())?
            .integer(i32::MIN as i64)
            .map_err(err.clone())? as i32;
        self.random.restore(rng)?;
        let chats = reader.field("pendingChats").map_err(err.clone())?;
        let mut pending = Vec::new();
        if let Some(items) = chats.raw().and_then(|value| value.as_array()) {
            for item in items {
                let cell = SaveReader::with_path(item, "pendingChat");
                let time = cell
                    .field("time")
                    .map_err(err.clone())?
                    .number()
                    .map_err(err.clone())?;
                let event = cell.field("event").map_err(err.clone())?;
                let event = event
                    .raw()
                    .ok_or_else(|| err_value(err.clone(), "pendingChat.event"))?;
                pending.push(PendingChat {
                    time,
                    event: chat_event_from(event),
                });
            }
        }
        self.pending_chats = pending;
        Ok(())
    }
}

impl<B: BrainHost, C: RereleaseCallbacks + Default> RereleaseOrders for RereleaseBotBehavior<B, C> {
    fn request_move_to_point(&mut self, point: (f64, f64, f64)) {
        self.brain.request_move_to_point(point);
    }

    fn request_follow_entity(&mut self, entity: i32, origin: (f64, f64, f64)) {
        self.brain.request_follow_entity(entity, origin);
    }

    fn clear_explicit_goal(&mut self) {
        self.brain.clear_explicit_goal();
    }

    fn goal_status(&self) -> i32 {
        self.brain.goal_status()
    }
}

fn chat_event_json(event: &BotChatEvent) -> serde_json::Value {
    serde_json::json!({
        "locstring": event.locstring,
        "type": event.kind,
        "delayMs": event.delay_ms,
        "teamOnly": event.team_only,
    })
}

fn err_value(
    err: impl Fn(quake_persistence::save_value::SaveFormatError) -> String,
    what: &'static str,
) -> String {
    err(quake_persistence::save_value::SaveFormatError {
        path: what.to_string(),
        message: "expected checkpoint value".to_string(),
    })
}

fn chat_event_from(value: &serde_json::Value) -> BotChatEvent {
    use quake_persistence::save_value::SaveReader;
    let reader = SaveReader::with_path(value, "chatEvent");
    let locstring = reader
        .field("locstring")
        .map(|cell| cell.string().unwrap_or_default())
        .unwrap_or_default();
    let kind = reader
        .field("type")
        .map(|cell| cell.string().unwrap_or_default())
        .unwrap_or_default();
    let delay_ms = reader
        .field("delayMs")
        .map(|cell| cell.number().unwrap_or(0.0))
        .unwrap_or(0.0);
    let team_only = reader
        .field("teamOnly")
        .map(|cell| cell.boolean().unwrap_or(false))
        .unwrap_or(false);
    BotChatEvent {
        locstring,
        kind,
        delay_ms,
        team_only,
    }
}

struct DummyCallbacks;

impl RereleaseCallbacks for DummyCallbacks {
    fn time(&self) -> f64 {
        0.0
    }
    fn pre_think(&mut self, _name: RereleaseThinkCallback, _orders: &mut dyn RereleaseOrders) {}
    fn post_think(&mut self, _name: RereleaseThinkCallback, _command: &BotUsercmd) {}
    fn chat(&mut self, _event: &BotChatEvent) {}
    fn select_weapon(&mut self, _weapon_number: i32) {}
    fn weapon_impulse(&mut self, _weapon_number: i32) -> i32 {
        0
    }
    fn human_teammate_near(&self) -> bool {
        false
    }
}

// The swap-dummy requires a default; constructors take C: Default.
fn dummy_callbacks<C: Default>() -> C {
    C::default()
}

#[cfg(test)]
mod tests {
    use super::super::world::{BotSelfState, BotSound, BotTrace, BotWorld};
    use super::*;

    struct StubBrain {
        moved: Vec<(f64, f64, f64)>,
        followed: Vec<(i32, (f64, f64, f64))>,
        cleared: i32,
        status: i32,
        thinks: i32,
    }

    impl BrainHost for StubBrain {
        fn think(&mut self, _world: &dyn BotWorld) -> BotUsercmd {
            self.thinks += 1;
            BotUsercmd::empty()
        }

        fn set_objective_goal(&mut self, _point: Option<(f64, f64, f64)>) {}

        fn request_move_to_point(&mut self, point: (f64, f64, f64)) {
            self.moved.push(point);
        }

        fn request_follow_entity(&mut self, entity: i32, origin: (f64, f64, f64)) {
            self.followed.push((entity, origin));
        }

        fn clear_explicit_goal(&mut self) {
            self.cleared += 1;
        }

        fn goal_status(&self) -> i32 {
            self.status
        }

        fn reset_for_level(&mut self) {}

        fn set_game_mode(&mut self, _mode: i32) {}

        fn checkpoint(&self) -> serde_json::Value {
            serde_json::json!({ "thinks": self.thinks })
        }

        fn restore(&mut self, checkpoint: &serde_json::Value) {
            self.thinks = checkpoint["thinks"].as_i64().unwrap_or(0) as i32;
        }
    }

    #[derive(Default)]
    struct StubCallbacks {
        time: f64,
        pre: Vec<String>,
        post: Vec<String>,
        chats: Vec<String>,
    }

    impl RereleaseCallbacks for StubCallbacks {
        fn time(&self) -> f64 {
            self.time
        }

        fn pre_think(&mut self, name: RereleaseThinkCallback, _orders: &mut dyn RereleaseOrders) {
            self.pre.push(name.to_string());
        }

        fn post_think(&mut self, name: RereleaseThinkCallback, _command: &BotUsercmd) {
            self.post.push(name.to_string());
        }

        fn chat(&mut self, event: &BotChatEvent) {
            self.chats.push(event.locstring.clone());
        }

        fn select_weapon(&mut self, _weapon_number: i32) {}

        fn weapon_impulse(&mut self, _weapon_number: i32) -> i32 {
            0
        }

        fn human_teammate_near(&self) -> bool {
            false
        }
    }

    struct StubWorld;

    impl BotWorld for StubWorld {
        fn time(&self) -> f64 {
            0.0
        }
        fn frame_time(&self) -> f64 {
            0.016
        }
        fn self_state(&self) -> BotSelfState {
            BotSelfState {
                id: 0,
                origin: (0.0, 0.0, 0.0),
                velocity: (0.0, 0.0, 0.0),
                view_angles: (0.0, 0.0, 0.0),
                eye: (0.0, 0.0, 0.0),
                health: 100,
                armor: 0,
                items: 0,
                ammo: vec![],
                current_weapon: 0,
                on_ground: true,
                water_level: 0,
                air_seconds: None,
                on_lift: None,
                team: 0,
                dead: false,
                has_protection: false,
                max_armor: None,
                carrying_objective: None,
            }
        }
        fn trace_line(&self, _start: (f64, f64, f64), end: (f64, f64, f64)) -> BotTrace {
            BotTrace {
                fraction: 1.0,
                endpos: end,
                startsolid: false,
                hit_id: -1,
            }
        }
        fn trace_box(
            &self,
            _start: (f64, f64, f64),
            _mins: (f64, f64, f64),
            _maxs: (f64, f64, f64),
            end: (f64, f64, f64),
        ) -> BotTrace {
            BotTrace {
                fraction: 1.0,
                endpos: end,
                startsolid: false,
                hit_id: -1,
            }
        }
        fn point_contents(&self, _point: (f64, f64, f64)) -> i32 {
            0
        }
        fn entities(&self) -> Vec<super::super::world::BotEntity> {
            vec![]
        }
        fn hearing(&self) -> Vec<BotSound> {
            vec![]
        }
        fn nav(&self) -> Option<Box<dyn super::super::nav::BotNavigation>> {
            None
        }
    }

    #[test]
    fn hooks_and_chat_drain() {
        let brain = StubBrain {
            moved: vec![],
            followed: vec![],
            cleared: 0,
            status: 2,
            thinks: 0,
        };
        let mut behavior =
            RereleaseBotBehavior::new(brain, StubCallbacks::default(), "q1-rerelease", "def", 1);
        behavior.push_chat(BotChatEvent {
            locstring: "$x".to_string(),
            kind: "misc".to_string(),
            delay_ms: 500.0,
            team_only: false,
        });
        let world = StubWorld;
        behavior.think(&world);
        assert_eq!(behavior.callbacks.pre, vec!["Bot_PreThink"]);
        assert_eq!(behavior.callbacks.post, vec!["Bot_PostThink"]);
        assert!(behavior.callbacks.chats.is_empty());
        behavior.callbacks.time = 0.6;
        behavior.think(&world);
        assert_eq!(behavior.callbacks.chats, vec!["$x"]);
        assert_eq!(behavior.brain.thinks, 2);
        let saved = behavior.checkpoint();
        assert_eq!(saved["version"], 1);
        assert!(behavior.restore(&saved).is_ok());
        behavior.reset_for_level(3);
        behavior.request_move_to_point((1.0, 2.0, 3.0));
        assert_eq!(behavior.brain.moved.len(), 1);
    }

    #[test]
    fn q2_hook_names() {
        let brain = StubBrain {
            moved: vec![],
            followed: vec![],
            cleared: 0,
            status: 0,
            thinks: 0,
        };
        let mut behavior =
            RereleaseBotBehavior::new(brain, StubCallbacks::default(), "q2-rerelease", "def", 1);
        behavior.think(&StubWorld);
        assert_eq!(behavior.callbacks.pre, vec!["Bot_BeginFrame"]);
        assert_eq!(behavior.callbacks.post, vec!["Bot_EndFrame"]);
    }
}

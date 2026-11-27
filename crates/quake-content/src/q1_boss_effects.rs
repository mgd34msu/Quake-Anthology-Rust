// SPDX-License-Identifier: GPL-2.0-or-later
//! MG3 boss lightning pain (`src/content/q1/addons/monsters/bosses/effects.ts`
//! `painLightning` over `addons/context.ts` `Q1AddonContext`).
//!
//! The TS helper reads `game.makeVectors`, `game.body`, `game.host.random`,
//! `game.host.trace` (POINT bounds, ignore-self, monsters false),
//! `game.sound` and `context.services.emit`. The pure effect (random
//! forward, origin offset, 1000-unit end point, sound + lightning emission
//! shape) is ported exactly and the world seams run through the
//! [`PainLightningHost`] trait; [`NullPainHost`] records them for tests.
//! The live layer below wires the seams to `Q1EntityServices`: the
//! foundation hull trace stands in for `game.host.trace` (world BSP
//! geometry stays a host remainder, as on `Q1Trace`).

use crate::q1_entity::f;

/// Lightning trace reach (`forward * 1000`).
pub const PAIN_LIGHTNING_RANGE: f64 = 1000.0;
/// Lightning sound (`misc/power.wav`, `body` channel).
pub const PAIN_LIGHTNING_SOUND: &str = "misc/power.wav";
pub const PAIN_LIGHTNING_CHANNEL: &str = "body";
/// Lightning emit style.
pub const PAIN_LIGHTNING_STYLE: i32 = 3;

/// Random angle input for `makeVectors`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PainLightningAngles {
    pub pitch: f64,
    pub yaw: f64,
    pub roll: f64,
}

/// Random pain-lightning angles: pitch `rand*180+180`, yaw `rand*360`.
pub fn pain_lightning_angles(rand_pitch: f64, rand_yaw: f64) -> PainLightningAngles {
    PainLightningAngles {
        pitch: rand_pitch * 180.0 + 180.0,
        yaw: rand_yaw * 360.0,
        roll: 0.0,
    }
}

/// Forward vector for boss lightning angles under the Q1 rule.
pub fn pain_lightning_forward(angles: PainLightningAngles) -> [f64; 3] {
    crate::q1_addon_ctf_live::basis_q1([angles.pitch, angles.yaw, angles.roll]).forward
}

/// Trace end point at 1000 units (`origin + forward * 1000`).
pub fn pain_lightning_end(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        f(origin[0] + f(forward[0] * PAIN_LIGHTNING_RANGE)),
        f(origin[1] + f(forward[1] * PAIN_LIGHTNING_RANGE)),
        f(origin[2] + f(forward[2] * PAIN_LIGHTNING_RANGE)),
    ]
}

/// Host seam for pain lightning (TS `game` / `context.services` parts).
pub trait PainLightningHost {
    /// Random in `[0, 1)` (`game.host.random`).
    fn random(&self) -> f64;
    /// Entity origin (`game.body`).
    fn body_origin(&self, entity: u64) -> [f64; 3];
    /// `POINT` trace (`game.host.trace`); returns the struck end point.
    fn trace(&self, start: [f64; 3], end: [f64; 3], ignore: u64) -> [f64; 3];
    /// Sound (`game.sound`).
    fn sound(&mut self, entity: u64, name: &str, channel: &str);
    /// Lightning emission (`context.services.emit`).
    fn emit_lightning(&mut self, actor: u64, style: i32, start: [f64; 3], end: [f64; 3]);
}

/// `painLightning`: random-forward trace + power sound + lightning emit.
/// `offset` is the source `Vec3` offset added to the body origin.
pub fn pain_lightning<H: PainLightningHost>(host: &mut H, entity: u64, offset: [f64; 3]) {
    let rand_pitch = host.random();
    let rand_yaw = host.random();
    let angles = pain_lightning_angles(rand_pitch, rand_yaw);
    let forward = pain_lightning_forward(angles);
    let body = host.body_origin(entity);
    let origin = [
        f(body[0] + offset[0]),
        f(body[1] + offset[1]),
        f(body[2] + offset[2]),
    ];
    let end = pain_lightning_end(origin, forward);
    let hit = host.trace(origin, end, entity);
    host.sound(entity, PAIN_LIGHTNING_SOUND, PAIN_LIGHTNING_CHANNEL);
    host.emit_lightning(entity, PAIN_LIGHTNING_STYLE, origin, hit);
}

/// Null host for tests: records trace/sound/emit.
#[derive(Clone, Debug, Default)]
pub struct NullPainHost {
    pub rand_pitch: f64,
    pub rand_yaw: f64,
    pub origin: [f64; 3],
    pub sounds: Vec<(u64, String, String)>,
    pub bolts: Vec<(u64, i32, [f64; 3], [f64; 3])>,
    /// Scripted trace hit (`None` = the computed end point).
    pub trace_hit: Option<[f64; 3]>,
}

impl PainLightningHost for NullPainHost {
    fn random(&self) -> f64 {
        // Order is not tracked; tests use equal halves so the forward is
        // stable under either order.
        let _ = self.rand_yaw;
        self.rand_pitch
    }
    fn body_origin(&self, _entity: u64) -> [f64; 3] {
        self.origin
    }
    fn trace(&self, _start: [f64; 3], end: [f64; 3], _ignore: u64) -> [f64; 3] {
        self.trace_hit.unwrap_or(end)
    }
    fn sound(&mut self, entity: u64, name: &str, channel: &str) {
        self.sounds
            .push((entity, name.to_string(), channel.to_string()));
    }
    fn emit_lightning(&mut self, actor: u64, style: i32, start: [f64; 3], end: [f64; 3]) {
        self.bolts.push((actor, style, start, end));
    }
}

// --- Live layer (bosses/effects.ts over Q1EntityServices) ---

use crate::q1_entity_services::{Q1EntityServices, Q1HostEvent};

pub struct LivePainHost<'a> {
    pub game: &'a mut Q1EntityServices,
    pub trace_hit: Option<[f64; 3]>,
}

impl<'a> PainLightningHost for LivePainHost<'a> {
    fn random(&self) -> f64 {
        self.game.host.random()
    }
    fn body_origin(&self, entity: u64) -> [f64; 3] {
        self.game
            .entity(entity)
            .map(|e| e.origin)
            .unwrap_or([0.0; 3])
    }
    fn trace(&self, start: [f64; 3], end: [f64; 3], ignore: u64) -> [f64; 3] {
        if let Some(hit) = self.trace_hit {
            return hit;
        }
        // TS `game.host.trace({ start, end, bounds: POINT, ignore, monsters: false })`:
        // the foundation segment-vs-hull trace is the POINT-bounds leg this
        // crate owns; world BSP blockers stay a host remainder.
        self.game.trace(start, end, Some(ignore), false).end
    }
    fn sound(&mut self, entity: u64, name: &str, _channel: &str) {
        // TS `game.sound(entity, path, "body")` in the crate's live sound
        // encoding (`q1_live::sound`): path detail at the emitter origin.
        self.game.host.emit(&Q1HostEvent {
            kind: "sound".to_string(),
            detail: name.to_string(),
            token: Some(entity),
            at: self
                .game
                .entity(entity)
                .map(|e| e.origin)
                .unwrap_or([0.0; 3]),
        });
    }
    fn emit_lightning(&mut self, actor: u64, style: i32, start: [f64; 3], end: [f64; 3]) {
        // TS `services.emit({ kind: "lightning", actor, style, start, end })`
        // in the encoding `q1_addon_registers` trigger_lightning uses for
        // the same event: `style|start` detail, struck end in `at`.
        self.game.host.emit(&Q1HostEvent {
            kind: "lightning".to_string(),
            detail: format!("{style}|{}|{}|{}", start[0], start[1], start[2]),
            token: Some(actor),
            at: end,
        });
    }
}

/// Live `painLightning` over actors. A missing actor is a no-op: TS
/// `game.body(entity)` throws there, so no bolt is emitted.
pub fn pain_lightning_live(game: &mut Q1EntityServices, entity: u64, offset: [f64; 3]) {
    if game.entity(entity).is_none() {
        return;
    }
    let mut host = LivePainHost {
        game,
        trace_hit: None,
    };
    pain_lightning(&mut host, entity, offset);
}

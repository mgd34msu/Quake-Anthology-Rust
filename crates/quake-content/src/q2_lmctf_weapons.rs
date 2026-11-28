// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 LMCTF weapon + admin kernels. Pure core of
//! `src/content/q2/multiplayer/lmctf/weapons.ts` and `admin.ts`.

use crate::q2_lmctf_match::LmctfMatch;
use crate::q2_lmctf_types::LmctfRules;

/// Plasma ammo cost.
pub const PLASMA_COST: i32 = 9;
/// Plasma double-cost flag (8192 suppresses the extra cell).
pub const DOUBLE_COST_FLAG: i32 = 8192;
/// Plasma empty sound cadence.
pub const EMPTY_CADENCE: f64 = 1.0;
/// Plasma vent frame.
pub const VENT_FRAME: i32 = 35;
/// Plasma player model.
pub const PLASMA_PLAYER_MODEL: i32 = 12;
/// Plasma kick speed.
pub const PLASMA_KICK: f64 = 2.0;
/// Plasma projection offsets.
pub const PLASMA_PROJECTION: [f64; 3] = [8.0, 8.0, -8.0];
/// Plasma quantity/warning.
pub const PLASMA_QUANTITY: i32 = 10;
pub const PLASMA_WARNING: i32 = 10;
/// Referee extra flag bits.
pub const FLAG_REFEREE: i32 = 2;
pub const FLAG_FORCED: i32 = 4;
/// Rcon flags.
pub const FLAG_RCON: i32 = 6;
/// Plasma mode message.
pub fn plasma_mode_text(bounce: bool) -> &'static str {
    if bounce {
        "bounce plasma\n"
    } else {
        "spread plasma\n"
    }
}

/// Plasma ammo cost with the double-cost flag.
pub fn plasma_cost(flags: i32) -> i32 {
    if (flags & DOUBLE_COST_FLAG) == 0 {
        PLASMA_COST + 1
    } else {
        PLASMA_COST
    }
}

/// Fires when ammo is at least 1.
pub fn can_fire(ammo: i32) -> bool {
    ammo >= 1
}

/// Vent sound: ready frame 35 with no attack.
pub fn vent_due(phase: &str, frame: i32, attack: bool, latched: bool, pending: bool) -> bool {
    phase == "ready" && frame == VENT_FRAME && !attack && !latched && !pending
}

/// Rcon grant flags.
pub fn rcon_flags(current: i32) -> i32 {
    current | FLAG_RCON
}

/// Referee grant flags: add 2, clear 4.
pub fn referee_flags(current: i32) -> i32 {
    (current | FLAG_REFEREE) & !FLAG_FORCED
}

/// Failed password clear.
pub fn failed_flags(current: i32) -> i32 {
    current & !FLAG_RCON
}

/// Referee check.
pub fn is_referee(extra: i32) -> bool {
    (extra & FLAG_REFEREE) != 0
}

/// Rcon check.
pub fn is_rcon(extra: i32) -> bool {
    (extra & FLAG_RCON) == FLAG_RCON
}

/// Pause command eligible (referee only).
pub fn pause_eligible(extra: i32) -> bool {
    is_referee(extra)
}

/// Outcome of `lmctfAdminCommand` (`admin.ts`).
///
/// `actor_print` goes to the command issuer, `broadcast_print` to all
/// players. The `LmctfMatch` argument is already mutated per the command.
#[derive(Clone, Debug, PartialEq)]
pub struct AdminOutcome {
    pub handled: bool,
    pub actor_print: Option<String>,
    pub broadcast_print: Option<String>,
}

impl AdminOutcome {
    fn actor(handled: bool, text: &str) -> Self {
        AdminOutcome {
            handled,
            actor_print: Some(text.to_string()),
            broadcast_print: None,
        }
    }

    fn unhandled() -> Self {
        AdminOutcome {
            handled: false,
            actor_print: None,
            broadcast_print: None,
        }
    }
}

/// `quadtime <seconds>` referee/rcon command (`lmctf60/g_cmds.c:1946-1969`, `1..=1199`).
pub fn lmctf_quadtime_command(
    rules: &mut LmctfRules,
    extra_flags: i32,
    args: &[&str],
) -> AdminOutcome {
    if (extra_flags & (FLAG_REFEREE | FLAG_RCON)) == 0 {
        return AdminOutcome::actor(true, "You are not a Referee\n");
    }
    let Some(secs) = args.first().and_then(|s| s.parse::<i32>().ok()) else {
        return AdminOutcome::actor(true, "USAGE: quadtime <seconds (1-1199)>\n");
    };
    if !(1..=1199).contains(&secs) {
        return AdminOutcome::actor(
            true,
            "Quad respawn time must be between 1 and 1199 seconds.\n",
        );
    }
    rules.quad_seconds = secs;
    AdminOutcome::actor(true, "Quad respawn updated\n")
}

/// Names handled by the referee block (`lock`/`unlock`/…).
pub const REFEREE_COMMANDS: [&str; 6] = [
    "lock",
    "unlock",
    "startmatch",
    "stopmatch",
    "gotomap",
    "quadtime",
];

/// `lmctfAdminCommand` dispatch (`src/content/q2/multiplayer/lmctf/admin.ts`).
///
/// Command names arrive lowercased from the runtime. `extra_flags` is the
/// issuer's `extraFlags`; `match` is mutated (pause/lock/start/stop/
/// changeMap) exactly like the TS source.
pub fn lmctf_admin_command(
    rules: &LmctfRules,
    match_: &mut LmctfMatch,
    extra_flags: &mut i32,
    name: &str,
    args: &[&str],
    now: f64,
    issuer_name: &str,
) -> AdminOutcome {
    let flags = *extra_flags;
    let password = args.join(" ");
    if matches!(name, "pausematch" | "unpausematch" | "pause_match") {
        if (flags & FLAG_REFEREE) != 0 {
            let text = match_.toggle_pause(rules.auto_lock);
            return AdminOutcome {
                handled: true,
                actor_print: None,
                broadcast_print: Some(text),
            };
        }
        return AdminOutcome::actor(true, "You are not a Referee\n");
    }
    if name == "referee" {
        let text = if password == rules.rcon_password {
            if password.is_empty() {
                "Rcon Mode is off\n".to_string()
            } else {
                *extra_flags |= FLAG_RCON;
                "You are now an Rcon\n".to_string()
            }
        } else if password == rules.ref_password {
            if password.is_empty() {
                "Referee Mode is off\n".to_string()
            } else {
                *extra_flags = (*extra_flags | FLAG_REFEREE) & !FLAG_FORCED;
                "You are now a Referee\n".to_string()
            }
        } else {
            *extra_flags &= !FLAG_RCON;
            "Incorrect Referee Password\n".to_string()
        };
        return AdminOutcome {
            handled: true,
            actor_print: Some(text),
            broadcast_print: None,
        };
    }
    if name == "match" {
        if (flags & FLAG_REFEREE) == 0 {
            return AdminOutcome::actor(true, "You are not a Referee\n");
        }
        let map = password;
        if map.is_empty() {
            return AdminOutcome::actor(true, "USAGE: match <mapname>\n");
        }
        if !rules.map_list.iter().any(|listed| listed == &map) {
            return AdminOutcome::actor(true, &format!("{map} is not a map from the maplist.\n"));
        }
        match_.change_map(map, true, rules.auto_lock);
        return AdminOutcome::actor(true, "Match countdown beginning.\n");
    }
    if !REFEREE_COMMANDS.contains(&name) {
        return AdminOutcome::unhandled();
    }
    if (flags & FLAG_REFEREE) == 0 {
        return AdminOutcome::actor(true, "Referee-only command denied.\n");
    }
    match name {
        "lock" | "unlock" => {
            match_.teams_locked = !match_.teams_locked;
            AdminOutcome {
                handled: true,
                actor_print: None,
                broadcast_print: Some(format!(
                    "Teams are now {}locked\n",
                    if match_.teams_locked { "" } else { "un" }
                )),
            }
        }
        "startmatch" => {
            if match_.phase != crate::q2_lmctf_match::MatchPhase::None {
                AdminOutcome::actor(true, "Match already running, stop it first\n")
            } else {
                match_.start(rules.countdown_seconds as f64, now, rules.auto_lock);
                AdminOutcome {
                    handled: true,
                    actor_print: None,
                    broadcast_print: None,
                }
            }
        }
        "stopmatch" => {
            if match_.phase == crate::q2_lmctf_match::MatchPhase::None {
                AdminOutcome::actor(true, "No match running\n")
            } else {
                match_.stop(rules.auto_lock);
                AdminOutcome {
                    handled: true,
                    actor_print: None,
                    broadcast_print: Some(format!("Match stopped by {issuer_name}\n")),
                }
            }
        }
        "gotomap" => {
            let map = password.to_lowercase();
            if !map.is_empty() && !rules.map_list.iter().any(|listed| listed == &map) {
                return AdminOutcome::actor(
                    true,
                    &format!("{map} is not a map from the maplist.\n"),
                );
            }
            if !map.is_empty() {
                match_.change_map(map, false, rules.auto_lock);
            }
            AdminOutcome {
                handled: true,
                actor_print: None,
                broadcast_print: None,
            }
        }
        _ => AdminOutcome::unhandled(),
    }
}

// ---------------------------------------------------------------------------
// Live layer (`LmctfWeapons` in `weapons.ts`): plasma fire/launch/impact
// orchestration over the cost/vent kernels above, driven through the
// shared [`Q2MpHost`] seam.
// ---------------------------------------------------------------------------

use crate::q2_lmctf_types::LmctfPlayerState;
use crate::q2_mp_ctf::{vscale, Q2MpHost};
use quake_contracts::identity::ActorId;
use std::collections::HashMap;

/// Plasma definition constants (`plasma` in `weapons.ts`).
pub const PLASMA_NAME: &str = "lmctf:plasma";
pub const PLASMA_ITEM: &str = "q2:weapon_plasma";
pub const PLASMA_CLASSNAME: &str = "weapon_plasma";
pub const PLASMA_AMMO: &str = "q2:ammo_cells";
pub const PLASMA_FIRE_LAST: i32 = 11;
pub const PLASMA_ACTIVATE_LAST: i32 = 3;
pub const PLASMA_IDLE_LAST: i32 = 46;
pub const PLASMA_DEACTIVATE_LAST: i32 = 51;
/// Goop speed / lifetime.
pub const GOOP_SPEED: f64 = 1200.0;
pub const GOOP_REFLECT_LIFETIME: f64 = 1.5;
pub const GOOP_SPREAD_LIFETIME: f64 = 3.0;
/// Goop damage.
pub const GOOP_REFLECT_DAMAGE: f64 = 39.0;
pub const GOOP_SPREAD_DAMAGE: f64 = 1.0;
pub const GOOP_IMPACT_DAMAGE: f64 = 28.0;
pub const GOOP_MEANS: i32 = 34;
pub const GOOP_ITEM: &str = "q2:weapon_plasma";

/// Direction → yaw/pitch angles (inverse of `movedir`).
pub fn direction_angles(direction: [f64; 3]) -> [f64; 3] {
    let length =
        (direction[0] * direction[0] + direction[1] * direction[1] + direction[2] * direction[2])
            .sqrt();
    if length == 0.0 {
        return [0.0, 0.0, 0.0];
    }
    let z = (direction[2] / length).clamp(-1.0, 1.0);
    let pitch = (-z.asin()).to_degrees();
    let yaw = direction[1].atan2(direction[0]).to_degrees();
    [pitch, yaw, 0.0]
}

/// Outcome of one plasma `fire` step.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlasmaFireOutcome {
    /// Dry fire: host runs `noAmmo`.
    pub empty: bool,
    /// Frame after the step.
    pub frame_next: i32,
    /// Empty-sound cadence after the step.
    pub empty_sound_time: f64,
    /// Whether the frame-4 shot launched goop.
    pub launched: bool,
}

/// `LmctfWeapons` live class (`weapons.ts`).
#[derive(Clone, Debug, Default)]
pub struct LmctfWeapons {
    /// Quad damage gate (`context.plasmaQuad`).
    pub plasma_quad: bool,
}

impl LmctfWeapons {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn think_callbacks() -> [&'static str; 1] {
        ["lmctf:plasma_free"]
    }
    pub fn touch_callbacks() -> [&'static str; 2] {
        ["lmctf:plasma_reflect_touch", "lmctf:plasma_spread_touch"]
    }

    /// Plasma mode toggle+print (`mode`).
    pub fn toggle_mode(
        host: &mut impl Q2MpHost,
        states: &mut HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
    ) -> bool {
        let bounce = match states.get_mut(actor) {
            Some(state) => {
                state.plasma_mode = !state.plasma_mode;
                state.plasma_mode
            }
            None => return false,
        };
        host.print(
            if bounce {
                "bounce plasma\n"
            } else {
                "spread plasma\n"
            },
            Some(actor),
            "high",
        );
        bounce
    }

    /// `think`: quad latch + vent sound + activation mode print.
    /// Returns `true` when the activation print fired.
    pub fn think(
        &mut self,
        host: &mut impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
        phase: &str,
        frame: i32,
        attack: bool,
        latched: bool,
        has_pending: bool,
        activating: bool,
    ) -> bool {
        self.plasma_quad = host.quad_until(actor) > host.now();
        if vent_due(phase, frame, attack, latched, has_pending) {
            host.entity_sound(actor, "weapons/plasma/vent.wav", 1, 1.0, 1);
        }
        if activating && phase == "ready" {
            let bounce = states.get(actor).map(|s| s.plasma_mode).unwrap_or(false);
            host.print(
                if bounce {
                    "bounce plasma\n"
                } else {
                    "spread plasma\n"
                },
                Some(actor),
                "high",
            );
            return true;
        }
        false
    }

    /// `fire`: cost, kick, sound, goop launch and ammo bookkeeping.
    /// `start`/`direction` are the host projection (`weapons.project`).
    pub fn fire(
        host: &mut impl Q2MpHost,
        states: &HashMap<ActorId, LmctfPlayerState>,
        actor: &ActorId,
        ammo: i32,
        frame: i32,
        empty_sound_time: f64,
        start: [f64; 3],
        direction: [f64; 3],
        kick_velocity: [f64; 3],
        kick_pitch: f64,
    ) -> PlasmaFireOutcome {
        let now = host.now();
        if !can_fire(ammo) {
            let mut next_empty = empty_sound_time;
            if now >= empty_sound_time {
                host.entity_sound(actor, "weapons/plasma/empty.wav", 2, 1.0, 1);
                next_empty = now + EMPTY_CADENCE;
            }
            return PlasmaFireOutcome {
                empty: true,
                frame_next: frame + 1,
                empty_sound_time: next_empty,
                launched: false,
            };
        }
        let mut launched = false;
        if frame == 4 {
            let reflect = states.get(actor).map(|s| s.plasma_mode).unwrap_or(false);
            host.weapon_kick(actor, vscale(kick_velocity, -1.0), kick_pitch);
            host.entity_sound(
                actor,
                if reflect {
                    "weapons/plasma/fire1.wav"
                } else {
                    "weapons/plasma/fire2.wav"
                },
                1,
                1.0,
                1,
            );
            // `lmctf60/plasma.c:555-557`: play `items/damage3.wav` on `CHAN_ITEM` (`3`) under Quad Damage.
            if host.quad_until(actor) > now {
                host.entity_sound(actor, "items/damage3.wav", 3, 1.0, 1);
            }
            Self::launch(host, actor, start, direction, reflect);
            launched = true;
            host.adjust_source_counter(actor, PLASMA_AMMO, -PLASMA_COST);
            if host.deathmatch_flags() & DOUBLE_COST_FLAG == 0 {
                host.adjust_source_counter(actor, PLASMA_AMMO, -1);
            }
            host.ammo_changed(actor, PLASMA_AMMO);
            let roll = host.random();
            host.set_damage_pitch(actor, -2.0);
            host.set_damage_roll(actor, (roll * 2.0 - 1.0) * 2.0);
            host.set_damage_time(actor, now + 0.5);
            host.player_noise(actor, start, "weapon");
        }
        PlasmaFireOutcome {
            empty: false,
            frame_next: frame + 1,
            empty_sound_time,
            launched,
        }
    }

    /// `launch`: bounce / spread goop entities.
    pub fn launch(
        host: &mut impl Q2MpHost,
        owner: &ActorId,
        start: [f64; 3],
        direction: [f64; 3],
        reflect: bool,
    ) {
        let angles = direction_angles(direction);
        let yaws: [f64; 3] = if reflect {
            [0.0, 0.0, 0.0]
        } else {
            [0.0, 10.0, -10.0]
        };
        let counts = if reflect { 1 } else { 3 };
        for yaw in &yaws[..counts] {
            let goop = host.create("goop");
            let dir = if *yaw == 0.0 {
                direction
            } else {
                crate::q2_entities::movedir([angles[0], angles[1] + yaw, 0.0])
            };
            let velocity = vscale(dir, GOOP_SPEED);
            host.set_owner(&goop, Some(owner));
            host.set_clip_mask(&goop, 0x6000003);
            host.set_server_flags(&goop, 2);
            host.set_damage(
                &goop,
                if reflect {
                    GOOP_REFLECT_DAMAGE
                } else {
                    GOOP_SPREAD_DAMAGE
                },
            );
            host.set_effects(&goop, 0x100000 | 0x2000);
            host.set_render_flags(&goop, 32);
            host.set_model(&goop, "sprites/s_plasma1.sp2");
            host.set_sound(&goop, "weapons/plasma/flyby.wav");
            host.set_touch(
                &goop,
                Some(if reflect {
                    "lmctf:plasma_reflect_touch"
                } else {
                    "lmctf:plasma_spread_touch"
                }),
            );
            if reflect {
                host.move_entity(
                    &goop,
                    start,
                    velocity,
                    [-12.0, -12.0, -12.0],
                    [12.0, 12.0, 12.0],
                );
            } else {
                host.move_entity(&goop, start, velocity, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]);
            }
            host.set_solid(&goop, "box");
            host.set_motion(
                &goop,
                if reflect {
                    "wall-bounce"
                } else {
                    "fly-missile"
                },
            );
            host.show(&goop);
            host.schedule(
                &goop,
                if reflect {
                    GOOP_REFLECT_LIFETIME
                } else {
                    GOOP_SPREAD_LIFETIME
                },
                "lmctf:plasma_free",
            );
        }
    }

    /// `free`: remove the goop.
    pub fn free(host: &mut impl Q2MpHost, goop: &ActorId) {
        host.remove(goop);
    }

    /// `reflect` / `spread` impact step.
    pub fn impact(
        &self,
        host: &mut impl Q2MpHost,
        goop: &ActorId,
        contact_other: Option<&ActorId>,
        surface_flags: i32,
        normal: [f64; 3],
        reflect: bool,
    ) {
        if (surface_flags & 4) != 0 {
            host.remove(goop);
            return;
        }
        if !reflect {
            if let Some(other) = contact_other {
                if host
                    .entity(other)
                    .map(|s| s.classname == "goop")
                    .unwrap_or(false)
                {
                    return;
                }
            }
        }
        let body = host.entity(goop).unwrap_or_default();
        let owner = body.owner.clone();
        let damage = (if reflect {
            GOOP_REFLECT_DAMAGE
        } else {
            GOOP_IMPACT_DAMAGE
        }) * if self.plasma_quad { 4.0 } else { 1.0 };
        let hurt = contact_other
            .map(|other| host.can_take_damage(other))
            .unwrap_or(false);
        if let Some(owner_id) = owner.as_ref() {
            if host.is_player(owner_id) {
                host.player_noise(owner_id, body.origin, "impact");
            }
        }
        if hurt {
            if let (Some(target), Some(owner_id)) = (contact_other, owner.as_ref()) {
                host.damage(target, Some(goop), Some(owner_id), damage, GOOP_MEANS, 4);
            }
        } else {
            host.emit_effect("q2:laser_sparks", body.origin, normal, 32, 176);
            // `lmctf60/plasma.c:99,158`: `T_RadiusDamage(self, self->owner, damage, NULL, damage + 70, MOD_PLASMA)`.
            host.radius_damage_at(
                goop,
                owner.as_ref(),
                damage,
                damage + 70.0,
                GOOP_MEANS,
                GOOP_ITEM,
            );
        }
        if reflect && !hurt {
            host.entity_sound(goop, "weapons/plasma/bounce.wav", 4, 1.0, 3);
            return;
        }
        host.entity_sound(goop, "weapons/plasma/hit.wav", 4, 1.0, 2);
        host.set_solid(goop, "none");
        host.set_touch(goop, None);
        host.set_model(goop, "sprites/s_plasma2.sp2");
        host.set_frame(goop, 0);
        host.set_sound(goop, "");
        host.set_origin(goop, back_pos(body.origin, body.velocity));
        host.set_velocity(goop, [0.0, 0.0, 0.0]);
        host.show(goop);
        host.schedule(goop, 0.1, "lmctf:plasma_free");
    }
}

/// Back-step origin (`add(body.origin, scale(body.velocity, -0.1))`).
fn back_pos(origin: [f64; 3], velocity: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + velocity[0] * -0.1,
        origin[1] + velocity[1] * -0.1,
        origin[2] + velocity[2] * -0.1,
    ]
}

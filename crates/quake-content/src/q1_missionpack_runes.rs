// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack runes + particles + triggers. Pure core of `rogue-runes.ts`,
//! `hipnotic-particles.ts`, and `hipnotic-triggers.ts`, plus the live
//! `RogueRunes` registration below (the rune session itself lives in
//! `q1_missionpack_world_live::RogueRunes`): the `rogue:rune_*` named
//! callbacks, the `rogue:runes` state-extension binding, and the damage /
//! weapon-rule remainders documented on `register_rogue_rune_callbacks`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::q1_callbacks::Q1CallbackHandlers;
use crate::q1_entity_services::Q1EntityServices;
use crate::q1_missionpack_world_live::RogueRunes;

/// Particle field plane from shrunk size (max - min - 16 per axis).
pub fn particle_plane(size: [f64; 3]) -> i32 {
    if size[0] > size[2] && size[1] > size[2] {
        2
    } else if size[0] <= size[2] && size[1] > size[0] {
        1
    } else {
        0
    }
}
/// Particle grid step (16).
pub const PARTICLE_STEP: f64 = 16.0;
/// Particle count/color defaults.
pub const PARTICLE_COUNT: i32 = 2;
pub const PARTICLE_COLOR: i32 = 192;
/// Particle field touch cooldown (0.5s) and unlock delay (+0.25s).
pub const PARTICLE_TOUCH_COOLDOWN: f64 = 0.5;
pub const PARTICLE_UNLOCK: f64 = 0.25;
/// Toggle wall displacement (+/-8000 per axis).
pub const TOGGLE_DISPLACE: f64 = 8000.0;
/// Wallsprite offset (0.2 along forward).
pub const WALLSPRITE_OFFSET: f64 = 0.2;
/// Wall sprite angle remap: y -1 -> x -90, y -2 -> x 90.
pub fn wallsprite_angles(angles: [f64; 3]) -> [f64; 3] {
    if angles[0] == 0.0 && angles[1] == -1.0 && angles[2] == 0.0 {
        [-90.0, 0.0, 0.0]
    } else if angles[0] == 0.0 && angles[1] == -2.0 && angles[2] == 0.0 {
        [90.0, 0.0, 0.0]
    } else {
        angles
    }
}

/// Waterfall defaults: count 100, speed 50, jitter count * (random - 0.5).
pub const WATERFALL_COUNT: f64 = 100.0;
pub const WATERFALL_SPEED: f64 = 50.0;
/// Damage threshold default health (60).
pub const THRESHOLD_HEALTH: f64 = 60.0;

/// Rune bits in spawn order.
pub const RUNE_BITS: [i32; 4] = [1, 2, 4, 8];
/// Rune respawn think (120s).
pub const RUNE_RESPAWN: f64 = 120.0;
/// Rune notice throttle (5s).
pub const RUNE_NOTICE: f64 = 5.0;
/// Regeneration gate: rune 8 held, health below 100.
pub const RUNE_REGEN_HEALTH: f64 = 100.0;
/// Regeneration tick.
pub fn regen_allowed(rune: i32, now: f64, next_regen: f64, health: f64) -> bool {
    rune & 8 != 0 && now >= next_regen && health < RUNE_REGEN_HEALTH
}

// ---------------------------------------------------------------------------
// Weapon-rules state seam (`rogue-runes.ts` `registerWeaponRules`).
// ---------------------------------------------------------------------------

/// Haste-eligible weapons for the red (4) rune refill (TS `attackDelay`
/// allowlist in `rogue-runes.ts`).
pub const ROGUE_HASTE_WEAPONS: &[&str] = &[
    "axe",
    "shotgun",
    "supershotgun",
    "grenadelauncher",
    "rocketlauncher",
    "rogue:multi-grenade",
    "rogue:multi-rocket",
    "rogue:plasma",
];

// Per-thread rune-session map backing the `rogue:runes` `fn`-pointer
// weapon rules.
//
// The named `rogue:rune_*` callbacks can close over the shared
// `Arc<Mutex<RogueRunes>>` (each handler clones the `Arc`). The
// `LiveWeaponRules` hooks (`RulesBeforeFire` / `RulesAttackDelay`) are
// plain `fn` pointers (`fn(&mut Q1EntityServices, u64)` /
// `fn(&Q1EntityServices, u64, f64) -> f64`) that cannot capture — the
// orchestrator cannot hand them the `Arc` without changing the
// `LiveWeaponRules` shapes in `q1_extensions` (which would break other
// crates). A thread-local side table keyed by the game address gives the
// `fn` hooks a stateful seam that shares the same session the named
// callbacks close over.
//
// Design:
// - Key is the `Q1EntityServices` pointer address (`*const` as `usize`).
//   The game lives in a stack slot / `Box` whose address is stable while
//   it is alive; the table is isolated per thread (matching the boss
//   runtime `thread_local!` precedent in
//   `q1_addon_boss_runtime::BOSS_MONSTERS_TLS`) so `cargo test`'s
//   parallel threads do not bleed state. Multiple games on one thread
//   keep distinct entries.
// - `register_rogue_rune_callbacks` inserts one entry per game before
//   registering the rules. The hooks below clone the `Arc` under the
//   `RefCell` borrow and then take the `Mutex` — they never hold the
//   `RefCell` borrow across the `Mutex` lock, and they tolerate a
//   missing entry (pass-through) so an orphan `LiveWeaponRules` that
//   was registered without this composition degrades to the base game.
// - The `&Q1EntityServices` shape of `RulesAttackDelay` still allows
//   interior mutation: the mutable rune state lives in the shared
//   `Mutex<RogueRunes>`, not in the game, and `game.host.emit` is
//   `&self`. TS mutates `hellNoise` inside `attackDelay`; the hook does
//   the same through the `Mutex` with an immutable game.
thread_local! {
    static ROGUE_RUNE_WEAPON_SESSIONS: RefCell<HashMap<usize, Arc<Mutex<RogueRunes>>>> = RefCell::new(HashMap::new());
}

fn rogue_rune_weapon_key(game: *const Q1EntityServices) -> usize {
    game as usize
}

fn rogue_rune_weapon_sessions_insert(game: *const Q1EntityServices, runes: Arc<Mutex<RogueRunes>>) {
    ROGUE_RUNE_WEAPON_SESSIONS.with(|sessions| {
        sessions
            .borrow_mut()
            .insert(rogue_rune_weapon_key(game), runes);
    });
}

fn rogue_rune_weapon_session(game: *const Q1EntityServices) -> Option<Arc<Mutex<RogueRunes>>> {
    ROGUE_RUNE_WEAPON_SESSIONS
        .with(|sessions| sessions.borrow().get(&rogue_rune_weapon_key(game)).cloned())
}

/// `rogue:runes` `beforeFire` hook: strength-rune attack sound
/// (TS `beforeFire: (_g, player) => this.attackSound(player.actor.id)`).
fn rogue_rune_before_fire(game: &mut Q1EntityServices, player: u64) {
    let session = rogue_rune_weapon_session(game as *const Q1EntityServices);
    if let Some(session) = session {
        let _ = session.lock().unwrap().attack_sound(game, player);
    }
}

/// `rogue:runes` `attackDelay` hook: haste-rune refill delay gated on
/// the weapon allowlist (TS `attackDelay` in `rogue-runes.ts`).
fn rogue_rune_attack_delay(game: &Q1EntityServices, player: u64, delay: f64) -> f64 {
    let weapon = game
        .entity(player)
        .map(|e| e.text("weapon"))
        .unwrap_or_default();
    if !ROGUE_HASTE_WEAPONS.contains(&weapon.as_str()) {
        return delay;
    }
    let session = rogue_rune_weapon_session(game as *const Q1EntityServices);
    match session {
        Some(session) => session.lock().unwrap().attack_delay(game, player, delay),
        None => delay,
    }
}

// ---------------------------------------------------------------------------
// Live layer (`rogue-runes.ts` `RogueRunes` registration).
// ---------------------------------------------------------------------------

/// Register the session-aware Rogue rune continuations
/// (`rogue:rune_respawn`, `rogue:rune_touch`, `rogue:rune_spawn`) and the
/// `rogue:runes` weapon rules (`beforeFire` / `attackDelay`), all over
/// one shared `Arc<Mutex<RogueRunes>>` session.
///
/// The TS registers each handler as a closure over the `RogueRunes`
/// session; these delegate to the same session through the
/// `Arc<Mutex<...>>` shape `q1_base_live::register_base_monster_callbacks`
/// uses. Keep one `Arc` for the session: registration clones it for the
/// three named callbacks, installs it in the per-thread weapon-rules
/// side table (see [`ROGUE_RUNE_WEAPON_SESSIONS`]) so the `fn`-pointer
/// rules reach the same session, and the state-extension
/// capture/restore (`RogueRunes::capture`/`::restore`) enrolls through
/// [`RogueRuneStateExtension`] over the same shared session, as are the
/// damage-source effects (`q1_combat::register_rogue_runes`): the
/// `Q1DamageEnv::with_runes` borrow is the damage seam, the thread-local
/// map is the weapon-rules seam. Ordering mirrors the TS `RogueRunes`
/// constructor: named spawns first, then the weapon rules.
///
/// Names and the weapon-rules id (`rogue:runes`) are registered directly
/// (no idempotent guard): a duplicate registration error is the signal
/// that the stateless `q1_missionpack_world_live::register_rogue_runes`
/// stubs ran first. Composition must call this instead of those stubs,
/// which otherwise shadow the session (`rogue:rune_spawn` is a no-op
/// there and `rogue:rune_touch` never grants the rune bit).
pub fn register_rogue_rune_callbacks(
    game: &mut Q1EntityServices,
    runes: Arc<Mutex<RogueRunes>>,
) -> Result<(), String> {
    let mut respawn = Q1CallbackHandlers::none();
    {
        let session = runes.clone();
        respawn.action = Some(Arc::new(move |game, token| {
            session.lock().unwrap().respawn(game, token)
        }));
    }
    game.named.register("rogue:rune_respawn", respawn)?;
    let mut touch = Q1CallbackHandlers::none();
    {
        let session = runes.clone();
        touch.touch = Some(Arc::new(move |game, token, other, _normal| {
            session.lock().unwrap().touch(game, token, other)
        }));
    }
    game.named.register("rogue:rune_touch", touch)?;
    let mut spawn = Q1CallbackHandlers::none();
    {
        let session = runes.clone();
        spawn.action = Some(Arc::new(move |game, token| {
            session.lock().unwrap().spawn_all(game, token)
        }));
    }
    game.named.register("rogue:rune_spawn", spawn)?;
    // Install the shared session for the `fn`-pointer weapon rules
    // before registering them so the hooks resolve it immediately.
    rogue_rune_weapon_sessions_insert(game as *const Q1EntityServices, Arc::clone(&runes));
    let mut weapon_rules = crate::q1_extensions::LiveWeaponRules::new("rogue:runes");
    weapon_rules.before_fire = Some(rogue_rune_before_fire);
    weapon_rules.attack_delay = Some(rogue_rune_attack_delay);
    game.register_weapon_rules(weapon_rules)?;
    Ok(())
}

/// `rogue:runes` checkpoint binding (TS `registerStateExtension`).
/// `Q1EntityServices` has no state-extension registry, so enrollment is
/// host-owned; this borrows the shared `Q1StateExtension` trait (same
/// shape as `q1_base_monsters::Q1BaseStateExtension`) and wraps the
/// shared `Arc<Mutex<RogueRunes>>` session the named callbacks close
/// over, delegating capture/restore to the session kernels.
#[derive(Clone, Debug)]
pub struct RogueRuneStateExtension {
    pub runes: Arc<Mutex<RogueRunes>>,
}

impl RogueRuneStateExtension {
    pub fn new(runes: Arc<Mutex<RogueRunes>>) -> Self {
        Self { runes }
    }
}

impl crate::q1_audit_port::Q1StateExtension for RogueRuneStateExtension {
    fn id(&self) -> &str {
        "rogue:runes"
    }

    fn capture(&self) -> Vec<u8> {
        self.runes.lock().unwrap().capture().into_bytes()
    }

    fn restore(&mut self, bytes: &[u8]) -> Result<(), String> {
        let saved = std::str::from_utf8(bytes)
            .map_err(|_| "Rogue runes state extension is not UTF-8".to_string())?;
        self.runes.lock().unwrap().restore(saved)
    }
}

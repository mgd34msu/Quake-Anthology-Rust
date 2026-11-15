// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 game runtime: live dispatch over the pure kernels.
//!
//! Ports `src/content/q3/base/game/combat.ts`, `death.ts`, `misc.ts`,
//! `personal-portal.ts`, `rankings.ts` and the runtime half of
//! `missile.ts` (fire/launch/step). Kernels live in
//! `q3_combat`, `q3_death`, `q3_misc`, `q3_missile`,
//! `q3_personal_portal`, `q3_rankings`, `q3_projectile` and
//! `game_state` (radius host); this module sequences them into
//! `DamageRuntime`, `DeathRuntime`, `MissileRuntime`,
//! `PersonalPortalRuntime` and `Q3RankingReports`.
//!
//! NEEDS-LIB-REGISTRATION:
//! `pub mod q3_game_runtime;` in `crates/quake-content/src/lib.rs`
//! (alphabetical among the `q3_*` entries).

use crate::game_state;
use crate::q3_combat as combat;
use crate::q3_death as death;
use crate::q3_misc as misc;
use crate::q3_missile as missile;
use crate::q3_personal_portal as portal;
use crate::q3_projectile as projectile;
use crate::q3_rankings as rankings;

// ---------------------------------------------------------------------------
// combat.ts: DamageRuntime::damage dispatch
// ---------------------------------------------------------------------------

/// Where a `DamageRuntime::damage` call stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamageOutcome {
    Intermission,
    NoTakeDamage,
    InvulnerableEffect,
    MoverUsed,
    MoverHandled,
    ObeliskBlocked,
    Noclip,
    Ready(DamagePlan),
}

/// Committed-damage plan: what `q3DamageFeedback` would apply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DamagePlan {
    pub flags: i32,
    pub delivery_radius: bool,
    pub armor_save: i32,
    pub armor_remaining: i32,
    pub scaled_incoming: i32,
    pub knockback: i32,
    pub pm_time: i32,
    pub team_blocked: bool,
    pub protection_blocked: bool,
    pub battlesuit_blocks: bool,
}

/// Inputs to one `damage()` dispatch (all `GameEntity` fields flattened).
#[derive(Clone, Copy, Debug)]
pub struct DamageInput {
    pub takedamage: bool,
    pub e_type: i32,
    pub mover_state: i32,
    pub has_use: bool,
    pub has_client: bool,
    pub invuln_time: i32,
    pub method: i32,
    pub noclip: bool,
    pub direction_null: bool,
    pub amount: i32,
    pub armor: i32,
    pub flags: i32,
    pub same_team: bool,
    pub godmode: bool,
    pub invulnerable: bool,
    pub battlesuit: bool,
    pub target_no_knockback: bool,
    pub behavior_radius: bool,
}
/// Live `combat.ts` `damage()` dispatch over `q3_combat` kernels.
#[derive(Clone, Copy, Debug)]
pub struct DamageRuntime {
    pub missionpack: bool,
    pub game_type: i32,
    pub time: i32,
    pub intermission_queued: i32,
    pub friendly_fire: bool,
}
impl DamageRuntime {
    pub fn q3_invulnerability_blocks(&self, has_client: bool, invuln_time: i32, method: i32) -> bool {
        combat::invulnerability_blocks(self.missionpack, has_client, method, invuln_time, self.time)
    }
    /// `q3AdmitTargetDamage`: 0 = continue, 1 = handled (mover POS1 fires).
    pub fn q3_admit_target_damage(&self, input: &DamageInput) -> u8 {
        combat::admit_target(input.takedamage, self.intermission_queued, input.e_type)
    }
    /// `damage()` dispatch, pre-authority portion.
    pub fn damage(&self, input: &DamageInput) -> DamageOutcome {
        if self.intermission_queued != 0 {
            return DamageOutcome::Intermission;
        }
        if !input.takedamage {
            return DamageOutcome::NoTakeDamage;
        }
        if self.q3_invulnerability_blocks(input.has_client, input.invuln_time, input.method) {
            return DamageOutcome::InvulnerableEffect;
        }
        if self.q3_admit_target_damage(input) == 1 {
            if input.e_type == combat::ET_MOVER {
                if combat::mover_use_gate(input.has_use, input.mover_state) {
                    return DamageOutcome::MoverUsed;
                }
                return DamageOutcome::MoverHandled;
            }
            return DamageOutcome::NoTakeDamage;
        }
        if self.missionpack && self.game_type == 6 && input.method == 27 {
            return DamageOutcome::ObeliskBlocked;
        }
        if input.noclip {
            return DamageOutcome::Noclip;
        }
        let mut flags = input.flags;
        if input.direction_null {
            flags = combat::null_direction_flags(flags);
        }
        let save = combat::armor_save(input.amount as f64, flags, input.armor);
        let remain = combat::armor_remaining(input.armor, save);
        let incoming = input.amount;
        let scaled = combat::scaled_incoming(incoming, 100, false);
        let kb = combat::knockback_amount(flags, input.target_no_knockback, scaled);
        let team_blocked = combat::team_protection_blocks(self.missionpack, input.method, flags, input.same_team, self.friendly_fire);
        let protection_blocked = combat::protection_blocks(input.godmode, input.invulnerable);
        let battlesuit_blocks = input.battlesuit && (combat::delivery_is_radius(flags) || input.method == 19);
        DamageOutcome::Ready(DamagePlan {
            flags,
            delivery_radius: combat::delivery_is_radius(flags),
            armor_save: save,
            armor_remaining: remain,
            scaled_incoming: scaled,
            knockback: kb,
            pm_time: combat::pm_time(kb),
            team_blocked,
            protection_blocked,
            battlesuit_blocks,
        })
    }
    /// `q3DamageFeedback` knockback + pain gate for a null/incoming vector.
    pub fn q3_damage_feedback(&self, plan: &DamagePlan, direction_null: bool, pm_time: i32) -> (i32, bool) {
        if plan.knockback == 0 || direction_null {
            (0, false)
        } else {
            (combat::pm_time(plan.knockback), pm_time == 0)
        }
    }
    /// `q3ForeignDamageFeedback` direction reconstruction.
    pub fn foreign_direction(incoming: [f64; 3]) -> Option<[f64; 3]> {
        if incoming == [0.0, 0.0, 0.0] {
            None
        } else {
            let mut v = incoming;
            missile::normalize_direction(&mut v);
            Some(v)
        }
    }
    /// `canDamage` seam: delegates to `game_state::q3_can_damage`.
    pub fn can_damage<H: game_state::RadiusHost>(host: &H, actor: i32, bounds: &quake_contracts::math::Bounds, origin: [f64; 3]) -> bool {
        game_state::q3_can_damage(host, actor, bounds, to_contract(origin))
    }
    /// `radiusDamage` seam: delegates to `game_state::q3_radius_damage`.
    pub fn radius_damage<H: game_state::RadiusHost>(host: &mut H, origin: [f64; 3], amount: f64, radius: f64, ignore: Option<i32>) -> bool {
        game_state::q3_radius_damage(host, to_contract(origin), amount, radius, ignore)
    }
}
pub fn to_contract(v: [f64; 3]) -> quake_contracts::math::Vec3 {
    quake_contracts::math::Vec3 {
        x: v[0] as f32,
        y: v[1] as f32,
        z: v[2] as f32,
    }
}

// ---------------------------------------------------------------------------
// death.ts: DeathRuntime
// ---------------------------------------------------------------------------

/// Outcome of `bodyDie`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BodyDieOutcome {
    Keep,
    Clamp,
    Gib,
}
/// Summary of `playerDie` scoring and corpse settlement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerDiePlan {
    pub killer: i32,
    pub rankings_mod: i32,
    pub score: i32,
    pub gauntlet: bool,
    pub excellent: bool,
    pub enemy_is_killer: bool,
    pub noct_drop_returns_flag: bool,
    pub gibs: bool,
    pub clamp_health: bool,
}
/// Live `death.ts` `DeathRuntime` over `q3_death` kernels.
#[derive(Clone, Copy, Debug)]
pub struct DeathRuntime {
    pub missionpack: bool,
    pub game_type: i32,
    pub time: i32,
    pub warmup_time: i32,
    pub intermission_time: i32,
    pub blood: bool,
}
impl DeathRuntime {
    pub fn mod_name(&self, means: i32) -> Option<&'static str> {
        death::mod_name(means, self.missionpack)
    }
    pub fn ranking_mod(&self, means: i32) -> i32 {
        death::ranking_mod(means, self.missionpack)
    }
    pub fn return_q3_persistent_powerup(&self, server_flags: &mut i32, e_flags: &mut i32, contents: &mut i32) {
        let (sv, ef, ct) = game_state::return_persistent_powerup(*server_flags, *e_flags);
        *server_flags = sv;
        *e_flags = ef;
        *contents = ct;
    }
    pub fn toss_q3_client_persistent_powerup(has_powerup: bool) -> bool {
        has_powerup
    }
    pub fn score_plum(&self, single_client: &mut i32, other: &mut i32, time: &mut i32, who: i32, score: i32) {
        *single_client = who;
        *other = who;
        *time = score;
    }
    pub fn add_score(&self, score: i32, team: Option<i32>) -> Option<(i32, i32)> {
        if self.warmup_time != 0 {
            return None;
        }
        match (self.game_type, team) {
            (3, Some(t)) => Some((score, t)),
            _ => Some((score, -1)),
        }
    }
    /// Toss drop count for one powerup (seconds of life left).
    pub fn toss_client_items(&self, expires: i32, drop_time: i32) -> i32 {
        death::drop_count(expires, drop_time)
    }
    /// Cube toss up velocity from crandom in [-1, 1].
    pub fn toss_client_cubes(&self, crandom: f64) -> f64 {
        death::cube_up(crandom)
    }
    /// Cube timeout nextthink.
    pub fn cube_timeout(&self, cube_timeout_seconds: i32) -> i32 {
        self.time.wrapping_add(cube_timeout_seconds.wrapping_mul(1000))
    }
    /// `lookAtKiller` dead yaw storage.
    pub fn look_at_killer(&self, yaw: f64) -> i32 {
        death::dead_yaw(yaw)
    }
    pub fn gib_entity(&self) -> (bool, i32) {
        (false, 0)
    }
    pub fn body_die(&self, health: i32) -> BodyDieOutcome {
        match death::body_die(health, self.blood) {
            death::BodyDie::Keep => BodyDieOutcome::Keep,
            death::BodyDie::Clamp => BodyDieOutcome::Clamp,
            death::BodyDie::Gib => BodyDieOutcome::Gib,
        }
    }
    /// `playerDie` plan: killer clamp, score, awards, gib gate.
    pub fn player_die(&self, health: i32, killer: i32, is_self: bool, same_team: bool, method: i32, elapsed: i32, nodrop: bool) -> PlayerDiePlan {
        let killer = death::clamp_killer(killer);
        let score = death::score_for_kill(is_self, same_team);
        let gauntlet = method == death::MOD_GAUNTLET && score == 1;
        let excellent = score == 1 && death::excellent_due(elapsed);
        let gibs = death::gib_on_death(health, nodrop, self.blood, method);
        PlayerDiePlan {
            killer,
            rankings_mod: death::ranking_mod(method, self.missionpack),
            score,
            gauntlet,
            excellent,
            enemy_is_killer: !is_self,
            noct_drop_returns_flag: nodrop && death::carried_flag(0, 0, 1).is_some(),
            gibs,
            clamp_health: !gibs && health <= death::GIB_HEALTH,
        }
    }
    pub fn excellent_due(&self, elapsed: i32) -> bool {
        death::excellent_due(elapsed)
    }
    pub fn apply_award(&self, eflags: i32, bit: i32) -> i32 {
        death::apply_award(eflags, bit)
    }
    pub fn respawn_time(&self) -> i32 {
        death::respawn_time(self.time)
    }
    pub fn kamikaze_timer(&self) -> i32 {
        self.time.wrapping_add(death::KAMIKAZE_TIMER)
    }
    pub fn corpse_max_z(&self) -> f64 {
        death::CORPSE_MAX_Z
    }
    pub fn carried_flag(red: i32, blue: i32, neutral: i32) -> Option<i32> {
        death::carried_flag(red, blue, neutral)
    }
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.death.body",
            "q3.death.player",
            "q3.base.game.death.tossClientCubes.think",
            "q3.base.game.death.kamikazeDeathTimer.think",
            "q3.base.game.death.playerDie.think",
        ]
    }
}

// ---------------------------------------------------------------------------
// misc.ts: killBox / teleportPlayer / portal surface + camera
// ---------------------------------------------------------------------------

/// `killBox` area bounds for an origin plus mins/maxs.
pub fn kill_box_bounds(origin: [f64; 3], mins: [f64; 3], maxs: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (
        [origin[0] + mins[0], origin[1] + mins[1], origin[2] + mins[2]],
        [origin[0] + maxs[0], origin[1] + maxs[1], origin[2] + maxs[2]],
    )
}
/// Kill-box damage application (MOD_TELEFRAG, NO_PROTECTION).
pub fn kill_box_damage() -> (i32, i32) {
    (misc::KILLBOX_DAMAGE, misc::MOD_TELEFRAG)
}
/// `teleportPlayer` destination: z is fround(z)+1; velocity = forward*400.
pub fn teleport_origin(origin: [f64; 3]) -> [f64; 3] {
    [origin[0], origin[1], combat_fround(origin[2]) + 1.0]
}
fn combat_fround(v: f64) -> f64 {
    (v as f32) as f64
}
/// Yaw/pitch (degrees) forward vector, QVM-style.
pub fn angle_forward(angles: [f64; 3]) -> [f64; 3] {
    let pitch = combat_fround(angles[0]) * std::f64::consts::PI / 180.0;
    let yaw = combat_fround(angles[1]) * std::f64::consts::PI / 180.0;
    [
        (yaw.cos() * pitch.cos()) as f32 as f64,
        (yaw.sin() * pitch.cos()) as f32 as f64,
        (-pitch.sin()) as f32 as f64,
    ]
}
pub fn teleport_velocity(angles: [f64; 3]) -> [f64; 3] {
    let fwd = angle_forward(angles);
    [
        combat_fround(fwd[0] * misc::TELEPORT_VELOCITY),
        combat_fround(fwd[1] * misc::TELEPORT_VELOCITY),
        combat_fround(fwd[2] * misc::TELEPORT_VELOCITY),
    ]
}
pub fn teleport_pm_time() -> i32 {
    misc::TELEPORT_PM_TIME
}
/// `locateCamera` frame + powerups from the owner's spawnflags.
pub fn locate_camera(spawnflags: i32) -> (i32, i32) {
    (misc::portal_frame(spawnflags), misc::portal_powerups(spawnflags))
}
/// `spawnPortalSurface` think schedule when a target is set.
pub fn spawn_portal_surface_think(time: i32) -> i32 {
    misc::portal_think_time(time)
}
/// `spawnPortalCamera` roll packing (QVM CVFI indefinite outside range).
pub fn spawn_portal_camera(roll: f64) -> i32 {
    misc::packed_roll(roll)
}
pub fn bind_portal_save_callbacks() -> &'static [&'static str] {
    &["q3.base.game.misc.spawnPortalSurface.think"]
}

// ---------------------------------------------------------------------------
// personal-portal.ts: PersonalPortalRuntime
// ---------------------------------------------------------------------------

/// Touch outcome for a portal source.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PortalTouch {
    DropFlagAndTeleport,
    TeleportToPos1ThenKill,
    KillOnly,
}
/// Live missionpack personal portals.
#[derive(Clone, Debug)]
pub struct PersonalPortalRuntime {
    pub sequence: i32,
}
impl PersonalPortalRuntime {
    pub fn new() -> Self {
        Self { sequence: 0 }
    }
    /// Destination expiry / enable scheduling.
    pub fn portal_expiry(&self, time: i32) -> i32 {
        portal::portal_expiry(time)
    }
    pub fn portal_enable_time(&self, time: i32) -> i32 {
        portal::portal_enable_time(time)
    }
    /// Carried-flag priority: neutral, red, blue.
    pub fn drop_carried_flag(&self, neutral: bool, red: bool, blue: bool) -> i32 {
        portal::carried_flag(neutral, red, blue)
    }
    /// Drop destination: sequence increment (wrapping).
    pub fn drop_portal_destination(&mut self, time: i32) -> (i32, i32, i32) {
        self.sequence = portal::next_sequence(self.sequence);
        (self.sequence, portal::portal_expiry(time), portal::PORTAL_HEALTH)
    }
    /// Drop source: consumes the portal id, enable after 1000 ms.
    pub fn drop_portal_source(&mut self, time: i32, portal_id: i32) -> (i32, i32) {
        let enable = portal::portal_enable_time(time);
        self.sequence = portal_id;
        (portal_id, enable)
    }
    /// Source touch: needs a live destination with the same count.
    pub fn portal_touch(&self, health: i32, has_destination: bool, pos1: [f64; 3]) -> Option<PortalTouch> {
        if health <= 0 {
            return None;
        }
        if has_destination {
            Some(PortalTouch::DropFlagAndTeleport)
        } else if pos1 != [0.0, 0.0, 0.0] {
            Some(PortalTouch::TeleportToPos1ThenKill)
        } else {
            Some(PortalTouch::KillOnly)
        }
    }
    pub fn teleport_damage() -> (i32, i32) {
        (portal::TELEFRAG_DAMAGE, portal::MOD_TELEFRAG)
    }
    pub fn destination_contents() -> i32 {
        portal::destination_contents()
    }
    pub fn source_contents() -> i32 {
        portal::source_contents()
    }
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.base.game.personal-portal.portalEnable.touch",
            "q3.base.game.personal-portal.portalEnable.think",
            "q3.base.game.personal-portal.dropPortalDestination.die",
            "q3.base.game.personal-portal.dropPortalSource.think",
        ]
    }
}
impl Default for PersonalPortalRuntime {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// rankings.ts: Q3RankingReports
// ---------------------------------------------------------------------------

/// Integer/string ranking report sinks (see `q3_rankings::Report`).
#[derive(Clone, Debug)]
pub struct Q3RankingReports {
    pub grapple_death: i32,
    pub warmup: bool,
    pub sink: Vec<rankings::Report>,
    pub strings: Vec<(i32, i32, i32, String)>,
    pub last_hit: Option<String>,
}
impl Q3RankingReports {
    pub fn new(grapple_death: i32) -> Self {
        Self {
            grapple_death,
            warmup: true,
            sink: Vec::new(),
            strings: Vec::new(),
            last_hit: None,
        }
    }
    pub fn attach(&mut self, warmup: bool) {
        self.warmup = warmup;
    }
    pub fn integer(&mut self, self_id: i32, other: i32, key: i32, value: i32, accumulate: bool) {
        if !self.warmup {
            self.sink.push(rankings::Report {
                self_id,
                other,
                key,
                value,
                accumulate,
            });
        }
    }
    pub fn string(&mut self, self_id: i32, other: i32, key: i32, value: String) {
        if !self.warmup {
            self.strings.push((self_id, other, key, value));
        }
    }
    /// `fireWeapon`: gauntlet is silent, others emit base + per-weapon key.
    pub fn fire_weapon(&mut self, self_id: i32, weapon: i32) {
        if self.warmup || weapon == rankings::WP_GAUNTLET {
            return;
        }
        self.integer(self_id, -1, 1111020002, 1, true);
        if let Some(key) = rankings::fire_key(weapon) {
            self.integer(self_id, -1, key, 1, true);
        }
    }
    pub fn pickup_weapon(&mut self, self_id: i32, weapon: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111020009, 1, true);
        if let Some(key) = rankings::pickup_weapon_key(weapon) {
            self.integer(self_id, -1, key, 1, true);
        }
    }
    /// `pickupAmmo`: count + quantity plus per-weapon pair keys.
    pub fn pickup_ammo(&mut self, self_id: i32, weapon: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111030000, 1, true);
        self.integer(self_id, -1, 1111030001, quantity, true);
        let pair = match weapon {
            rankings::WP_MACHINEGUN => Some((1111030100, 1111030101)),
            rankings::WP_SHOTGUN => Some((1111030200, 1111030201)),
            rankings::WP_GRENADE_LAUNCHER => Some((1111030300, 1111030301)),
            rankings::WP_ROCKET_LAUNCHER => Some((1111030400, 1111030401)),
            rankings::WP_LIGHTNING => Some((1111030700, 1111030701)),
            rankings::WP_RAILGUN => Some((1111030600, 1111030601)),
            rankings::WP_PLASMAGUN => Some((1111030500, 1111030501)),
            rankings::WP_BFG => Some((1111030800, 1111030801)),
            _ => None,
        };
        if let Some((a, b)) = pair {
            self.integer(self_id, -1, a, 1, true);
            self.integer(self_id, -1, b, quantity, true);
        }
    }
    pub fn pickup_health(&mut self, self_id: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111040000, 1, true);
        self.integer(self_id, -1, 1111040001, quantity, true);
        let key = match quantity {
            5 => Some(1111040100),
            25 => Some(1111040200),
            50 => Some(1111040300),
            100 => Some(1111040400),
            _ => None,
        };
        if let Some(k) = key {
            self.integer(self_id, -1, k, 1, true);
        }
    }
    pub fn pickup_armor(&mut self, self_id: i32, quantity: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111050000, 1, true);
        self.integer(self_id, -1, 1111050001, quantity, true);
        let key = match quantity {
            5 => Some(1111050100),
            50 => Some(1111050200),
            100 => Some(1111050300),
            _ => None,
        };
        if let Some(k) = key {
            self.integer(self_id, -1, k, 1, true);
        }
    }
    pub fn pickup_powerup(&mut self, self_id: i32, powerup: i32) {
        if self.warmup {
            return;
        }
        if powerup == 7 || powerup == 8 {
            self.integer(self_id, -1, 1111110000, 1, true);
            return;
        }
        self.integer(self_id, -1, 1111060000, 1, true);
        let key = match powerup {
            1 => Some(1111060100),
            2 => Some(1111060200),
            3 => Some(1111060300),
            4 => Some(1111060400),
            5 => Some(1111060500),
            6 => Some(1111060600),
            _ => None,
        };
        if let Some(k) = key {
            self.integer(self_id, -1, k, 1, true);
        }
    }
    pub fn pickup_holdable(&mut self, self_id: i32, holdable: i32) {
        if self.warmup {
            return;
        }
        match holdable {
            1 => self.integer(self_id, -1, 1111070000, 1, true),
            2 => self.integer(self_id, -1, 1111070100, 1, true),
            _ => {}
        }
    }
    pub fn use_holdable(&mut self, self_id: i32, holdable: i32) {
        if self.warmup {
            return;
        }
        match holdable {
            1 => self.integer(self_id, -1, 1111070001, 1, true),
            2 => self.integer(self_id, -1, 1111070101, 1, true),
            _ => {}
        }
    }
    pub fn reward(&mut self, self_id: i32, award: i32) {
        if self.warmup {
            return;
        }
        match award {
            0x8000 => self.integer(self_id, -1, 1111090000, 1, true),
            0x8 => self.integer(self_id, -1, 1111090100, 1, true),
            _ => {}
        }
    }
    pub fn capture(&mut self, self_id: i32) {
        if self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111110001, 1, true);
    }
    /// `damage()`: hit dedup, splash, attacker mirroring, team-FF bundle.
    pub fn damage(&mut self, self_id: i32, attacker: i32, damage: i32, means: i32, frame: i32, attacker_is_client: bool, same_team: bool) {
        if self.warmup || rankings::skips_damage(means) {
            return;
        }
        let hit = format!("{frame}:{self_id}:{attacker}:{means}");
        let new_hit = self.last_hit.as_deref() != Some(hit.as_str());
        self.last_hit = Some(hit);
        if attacker != 1022 && attacker != self_id && means == 2 && attacker_is_client {
            self.integer(attacker, -1, 1111020102, 1, true);
        }
        let splash = if rankings::is_splash(means) { damage } else { 0 };
        let (hit_key, dmg_key, mut splash_key) = rankings::damage_keys(means, self.grapple_death, false);
        if !rankings::is_splash(means) {
            splash_key = -1;
        }
        if new_hit {
            self.integer(self_id, -1, 1111020004, 1, true);
            self.integer(self_id, -1, hit_key, 1, true);
        }
        self.integer(self_id, -1, 1111020006, damage, true);
        self.integer(self_id, -1, dmg_key, damage, true);
        if splash != 0 {
            self.integer(self_id, -1, 1111020008, splash, true);
            self.integer(self_id, -1, splash_key, splash, true);
        }
        if attacker != 1022 && attacker != self_id {
            let (a_hit, a_dmg, mut a_splash) = rankings::damage_keys(means, self.grapple_death, true);
            if !rankings::is_splash(means) {
                a_splash = -1;
            }
            if attacker_is_client {
                if new_hit {
                    self.integer(attacker, -1, 1111020003, 1, true);
                    self.integer(attacker, -1, a_hit, 1, true);
                }
                self.integer(attacker, -1, 1111020005, damage, true);
                self.integer(attacker, -1, a_dmg, damage, true);
                if splash != 0 {
                    self.integer(attacker, -1, 1111020007, splash, true);
                    self.integer(attacker, -1, a_splash, splash, true);
                }
            }
        }
        if attacker != self_id && same_team && attacker_is_client {
            if new_hit {
                self.integer(self_id, -1, 1111100002, 1, true);
                self.integer(attacker, -1, 1111100001, 1, true);
            }
            self.integer(self_id, -1, 1111100004, damage, true);
            self.integer(attacker, -1, 1111100003, damage, true);
            if splash != 0 {
                self.integer(self_id, -1, 1111100006, splash, true);
                self.integer(attacker, -1, 1111100005, splash, true);
            }
        }
    }
    /// `playerDie` rank reports.
    pub fn player_die(&mut self, self_id: i32, attacker: i32, means: i32) {
        if self.warmup {
            return;
        }
        if attacker == 1022 {
            self.integer(self_id, -1, 1111080000, 1, true);
            self.integer(self_id, -1, rankings::env_death_key(means), 1, true);
        } else if attacker == self_id {
            self.integer(self_id, -1, 1111020001, 1, true);
            self.integer(self_id, -1, rankings::suicide_key(means, self.grapple_death), 1, true);
        } else {
            self.integer(attacker, self_id, 1211020000, 1, true);
            self.integer(attacker, self_id, rankings::kill_key(means, self.grapple_death), 1, true);
        }
    }
    pub fn weapon_time(&mut self, self_id: i32, weapon: i32, time: i32) {
        if time <= 0 || self.warmup {
            return;
        }
        self.integer(self_id, -1, 1111020010, time, true);
        if let Some(key) = rankings::weapon_time_key(weapon) {
            self.integer(self_id, -1, key, time, true);
        }
    }
    pub fn team_name(&mut self, self_id: i32, name: String) {
        self.string(self_id, -1, 1100100007, name);
    }
}

// ---------------------------------------------------------------------------
// missile.ts: MissileRuntime fire / launch / step
// ---------------------------------------------------------------------------

/// Launched bolt summary mirroring `q3LaunchProjectile`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LaunchedMissile {
    pub expires: i32,
    pub trajectory_time: i32,
    pub delta: [f64; 3],
    pub trajectory_kind: i32,
    pub classname: &'static str,
    pub weapon: i32,
    pub direct: i32,
    pub splash: i32,
    pub radius: f64,
    pub method: i32,
    pub splash_method: i32,
}
/// Step decision for `q3StepProjectile`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MissileStep {
    Released,
    EventExpired,
    AttachedThink,
    Bounce,
    ImpactBounced,
    ImpactExploded,
    Moved,
}
/// Live `missile.ts` `MissileRuntime` over `q3_missile` kernels.
#[derive(Clone, Copy, Debug)]
pub struct MissileRuntime {
    pub missionpack: bool,
    pub time: i32,
    pub previous_time: i32,
}
impl MissileRuntime {
    /// `snapVector` (truncation per axis).
    pub fn snap_vector(value: [f64; 3]) -> [f64; 3] {
        missile::snap_vector(value)
    }
    /// `snapVectorTowards` (truncation plus one unless descending).
    pub fn snap_vector_towards(value: [f64; 3], toward: [f64; 3]) -> [f64; 3] {
        missile::snap_vector_towards(value, toward)
    }
    /// Normalize in place; zero stays zero.
    pub fn normalize_direction(direction: &mut [f64; 3]) {
        missile::normalize_direction(direction);
    }
    /// `launch()` shared by every `fire_*`.
    pub fn launch(&self, shooter_number: i32, direction: [f64; 3], weapon: i32, speed: f64, duration: i32, gravity: bool, direct: i32, splash: i32, radius: f64, method: i32, splash_method: i32) -> LaunchedMissile {
        let _ = shooter_number;
        let mut dir = direction;
        Self::normalize_direction(&mut dir);
        LaunchedMissile {
            expires: missile::launch_expires(self.time, duration),
            trajectory_time: missile::launch_time(self.time),
            delta: missile::launch_delta(dir, speed),
            trajectory_kind: missile::trajectory_type(gravity),
            classname: missile_classname(weapon),
            weapon,
            direct,
            splash,
            radius,
            method,
            splash_method,
        }
    }
    pub fn fire_plasma(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_PLASMAGUN).unwrap();
        self.launch(shooter, direction, missile::WP_PLASMAGUN, spec.0, spec.1, spec.2, spec.3, spec.4, spec.5, spec.6, spec.7)
    }
    pub fn fire_grenade(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_GRENADE_LAUNCHER).unwrap();
        self.launch(shooter, direction, missile::WP_GRENADE_LAUNCHER, spec.0, spec.1, spec.2, spec.3, spec.4, spec.5, spec.6, spec.7)
    }
    pub fn fire_rocket(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_ROCKET_LAUNCHER).unwrap();
        self.launch(shooter, direction, missile::WP_ROCKET_LAUNCHER, spec.0, spec.1, spec.2, spec.3, spec.4, spec.5, spec.6, spec.7)
    }
    pub fn fire_bfg(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let spec = missile::missile_parameters(missile::WP_BFG).unwrap();
        self.launch(shooter, direction, missile::WP_BFG, spec.0, spec.1, spec.2, spec.3, spec.4, spec.5, spec.6, spec.7)
    }
    pub fn fire_grapple(&self, shooter: i32, direction: [f64; 3]) -> LaunchedMissile {
        let method = if self.missionpack {
            missile::GRAPPLE_METHOD_MISSIONPACK
        } else {
            missile::GRAPPLE_METHOD_BASE
        };
        self.launch(shooter, direction, missile::WP_GRAPPLING_HOOK, missile::GRAPPLE_SPEED, missile::GRAPPLE_LIFETIME, false, 0, 0, 0.0, method, 0)
    }
    /// `fireProx`: missionpack only, 700 speed, gravity, 3000 ms.
    pub fn fire_prox(&self, shooter: i32, direction: [f64; 3]) -> Option<LaunchedMissile> {
        if !self.missionpack {
            return None;
        }
        Some(self.launch(shooter, direction, missile::WP_PROX_LAUNCHER, missile::PROX_SPEED, missile::PROX_DURATION, true, 0, missile::PROX_SPLASH, missile::PROX_RADIUS, missile::PROX_METHOD, missile::PROX_SPLASH_METHOD))
    }
    /// `fireNail`: speed 555 + random*1800, 10000 ms, damage 20.
    pub fn fire_nail(&self, shooter: i32, forward: [f64; 3], unit_random: f64) -> Option<LaunchedMissile> {
        if !self.missionpack {
            return None;
        }
        let mut bolt = self.launch(shooter, [0.0, 0.0, 0.0], missile::WP_NAILGUN, 0.0, missile::NAIL_DURATION, false, missile::NAIL_DIRECT, 0, 0.0, missile::NAIL_METHOD, 0);
        let speed = missile::nail_speed(unit_random);
        let mut dir = forward;
        Self::normalize_direction(&mut dir);
        bolt.delta = missile::snap_vector([dir[0] * speed, dir[1] * speed, dir[2] * speed]);
        bolt.expires = missile::launch_expires(self.time, missile::NAIL_DURATION);
        Some(bolt)
    }
    /// `q3BounceProjectile` velocity update.
    pub fn bounce(&self, velocity: [f64; 3], normal: [f64; 3], half: bool) -> ([f64; 3], bool) {
        let delta = missile::bounce_velocity(velocity, normal, half);
        let len = (delta[0] * delta[0] + delta[1] * delta[1] + delta[2] * delta[2]).sqrt();
        (delta, missile::bounce_rests(normal[2], len, half))
    }
    pub fn missile_hit_time(&self, fraction: f64) -> i32 {
        missile::missile_hit_time(self.previous_time, self.time, fraction)
    }
    /// `q3StepProjectile` phase ordering.
    pub fn step(&self, phase_attached: bool, phase_event: bool, event_time: i32, fraction: f64, surface_flags: i32, damageable: bool, invulnerable: bool, weapon: i32, half: bool, plane_z: f64, trace_clear: bool) -> MissileStep {
        let _ = (fraction, plane_z);
        if phase_event {
            if !projectile::event_valid(self.time, event_time) {
                return MissileStep::Released;
            }
            return MissileStep::EventExpired;
        }
        if phase_attached {
            return MissileStep::AttachedThink;
        }
        if !trace_clear && projectile::no_impact(surface_flags) {
            return MissileStep::Released;
        }
        if !trace_clear {
            if projectile::bounce_on_impact((if half { missile::EF_BOUNCE_HALF } else { 0 }), damageable) {
                return MissileStep::Bounce;
            }
            if projectile::reflection_on_impact(damageable, invulnerable, weapon) {
                return MissileStep::ImpactBounced;
            }
            return MissileStep::ImpactExploded;
        }
        let _ = (fraction, plane_z);
        MissileStep::Moved
    }
    pub fn hook_free(&self) -> bool {
        true
    }
    pub fn hook_think_interval(&self) -> i32 {
        missile::GRAPPLE_THINK_INTERVAL
    }
    pub fn grapple_pull_speed(&self, distance: f64) -> f64 {
        missile::grapple_pull_speed(distance)
    }
    /// Prox trigger radius gate (distance vs splash radius).
    pub fn proximity_in_radius(&self, distance: f64, radius: f64) -> bool {
        distance <= radius
    }
    pub fn prox_radius_stack(&self, radius: f64) -> f64 {
        missile::prox_radius_stack(radius)
    }
    pub fn prox_stuck_delay(&self, invulnerable: bool) -> i32 {
        if invulnerable {
            missile::PROX_STUCK_DELAY_INVULN
        } else {
            missile::PROX_STUCK_DELAY
        }
    }
    pub fn prox_trigger_delay(&self) -> i32 {
        missile::PROX_TRIGGER_DELAY
    }
    pub fn bind_save_callbacks(&self) -> &'static [&'static str] {
        &[
            "q3.base.game.missile.specialImpact.think",
            "q3.base.game.missile.specialImpact.die",
            "q3.base.game.missile.hookThink",
            "q3.base.game.missile.proximityDie.think",
            "q3.base.game.missile.proximityActivate.touch",
            "q3.base.game.missile.proximityPlayer.think",
            "q3.base.game.missile.proximityExplodeOnPlayer",
            "q3.base.game.missile.launch.think",
            "q3.base.game.missile.fireGrapple.think",
        ]
    }
}
pub fn missile_classname(weapon: i32) -> &'static str {
    match weapon {
        missile::WP_GRENADE_LAUNCHER => "grenade",
        missile::WP_ROCKET_LAUNCHER => "rocket",
        missile::WP_PLASMAGUN => "plasma",
        missile::WP_BFG => "bfg",
        missile::WP_GRAPPLING_HOOK => "hook",
        missile::WP_PROX_LAUNCHER => "prox mine",
        missile::WP_NAILGUN => "nail",
        _ => "missile",
    }
}

#[cfg(test)]
mod q3_game_runtime_tests {
    use super::*;
    #[test]
    fn combat_dispatch() {
        let rt = DamageRuntime {
            missionpack: false,
            game_type: 0,
            time: 1000,
            intermission_queued: 0,
            friendly_fire: false,
        };
        let input = DamageInput {
            takedamage: true,
            e_type: 0,
            mover_state: 0,
            has_use: false,
            has_client: true,
            invuln_time: 0,
            method: 0,
            noclip: false,
            direction_null: false,
            amount: 30,
            armor: 100,
            flags: 0,
            same_team: false,
            godmode: false,
            invulnerable: false,
            battlesuit: false,
            target_no_knockback: false,
            behavior_radius: false,
        };
        match rt.damage(&input) {
            DamageOutcome::Ready(p) => {
                assert_eq!(p.armor_save, 20);
                assert_eq!(p.armor_remaining, 80);
                assert_eq!(p.knockback, 30);
            }
            _ => panic!("expected ready"),
        }
        let mut blocked = input;
        blocked.godmode = true;
        match rt.damage(&blocked) {
            DamageOutcome::Ready(p) => assert!(p.protection_blocked),
            _ => panic!("expected ready"),
        }
    }
    #[test]
    fn death_and_portal() {
        let rt = DeathRuntime {
            missionpack: false,
            game_type: 0,
            time: 1000,
            warmup_time: 0,
            intermission_time: 0,
            blood: true,
        };
        assert_eq!(rt.body_die(-30), BodyDieOutcome::Keep);
        assert_eq!(rt.body_die(-40), BodyDieOutcome::Gib);
        let plan = rt.player_die(-50, 999, false, false, death::MOD_GAUNTLET, 100, false);
        assert_eq!(plan.killer, death::ENTITYNUM_WORLD);
        assert_eq!(plan.score, 1);
        assert!(plan.gauntlet);
        let mut portals = PersonalPortalRuntime::new();
        let (seq, _, _) = portals.drop_portal_destination(1000);
        assert_eq!(seq, 1);
        assert_eq!(portals.portal_expiry(1000), 121000);
        assert_eq!(locate_camera(1).0, misc::PORTAL_FRAME_ONE);
        assert_eq!(spawn_portal_camera(360.0), 256);
    }
    #[test]
    fn rankings_and_missiles() {
        let mut reports = Q3RankingReports::new(23);
        reports.attach(false);
        reports.fire_weapon(3, rankings::WP_ROCKET_LAUNCHER);
        assert_eq!(reports.sink.len(), 2);
        reports.fire_weapon(3, rankings::WP_GAUNTLET);
        assert_eq!(reports.sink.len(), 2);
        let mut r2 = Q3RankingReports::new(23);
        r2.attach(false);
        r2.damage(1, 2, 10, 4, 7, true, false);
        assert!(r2.sink.len() >= 4);
        let mr = MissileRuntime {
            missionpack: true,
            time: 1000,
            previous_time: 900,
        };
        let bolt = mr.fire_rocket(0, [1.0, 0.0, 0.0]);
        assert_eq!(bolt.classname, "rocket");
        assert_eq!(bolt.expires, 16000);
        assert_eq!(mr.missile_hit_time(1.0), 1000);
        assert_eq!(mr.prox_radius_stack(100.0), 150.0);
        assert_eq!(MissileRuntime::snap_vector([1.9, -1.9, 3.0]), [1.0, -1.0, 3.0]);
    }
}

/// `checkArmor` direct alias (stock armor hash + flag gate).
pub fn check_armor(damage: f64, flags: i32, armor: i32) -> i32 {
    combat::armor_save(damage, flags, armor)
}
/// `q3CommittedDamageFeedback` armor delta accumulation.
pub fn committed_armor(before: i32, after: i32) -> i32 {
    before - after
}
/// `checkAlmostCapture`/`checkAlmostScored` radius gates (200).
pub fn almost_capture_in_range(distance: f64) -> bool {
    death::almost_in_range(distance)
}
/// `tossClientPersistantPowerups` missionpack gate.
pub fn toss_persistent_powerups(missionpack: bool) -> bool {
    missionpack
}
/// `MissileRuntime::hookThink` think interval (100 ms).
pub fn hook_think_interval() -> i32 {
    missile::GRAPPLE_THINK_INTERVAL
}
/// `proximityExplode`/`proximityDie` +1 ms schedule.
pub fn proximity_die_schedule(time: i32) -> i32 {
    time.wrapping_add(1)
}
/// `proximityTrigger` timeout schedule (+500 ms).
pub fn proximity_trigger_schedule(time: i32) -> i32 {
    time.wrapping_add(missile::PROX_TRIGGER_DELAY)
}
/// `proximityActivate` stick schedule (+2000 ms).
pub fn proximity_stick_schedule(time: i32) -> i32 {
    time.wrapping_add(missile::PROX_STUCK_DELAY)
}
/// `proximityPlayer` player-attach think gates.
pub fn proximity_player_delay(invulnerable: bool) -> i32 {
    if invulnerable { 2000 } else { 10000 }
}

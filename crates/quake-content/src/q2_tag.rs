// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 tag kernels. Pure core of
//! `src/content/q2/missionpacks/modes/tag.ts`: token ownership,
//! scoring, and bonus formulas.

/// Owner effect bit.
pub const OWNER_EFFECT: i32 = 0x20000000;
/// Friendly bit (0x8000000).
pub const FRIENDLY_BIT: i32 = 0x8000000;
/// Owner kill score.
pub const OWNER_KILL_SCORE: i32 = 3;
/// Owner death score.
pub const OWNER_DEATH_SCORE: i32 = 5;
/// Kills per quad award.
pub const KILLS_PER_QUAD: i32 = 5;
/// Bonus health.
pub const BONUS_HEALTH: i32 = 200;
/// Bonus armor spawnflags.
pub const BONUS_ARMOR_FLAGS: i32 = 0x10000;
/// Sphere/gib means forcing a drop.
pub const DROP_MEANS: [i32; 4] = [49, 53, 54, 55];
/// Touchable delay by contents: spike (bit 3) 3s, else 30s.
pub const TOUCHABLE_SPIKE: f64 = 3.0;
pub const TOUCHABLE: f64 = 30.0;
/// Dropped token spawnflags.
pub const DROP_SPAWNFLAGS: i32 = 0x10000;
/// Token effects.
pub const TOKEN_EFFECTS: i32 = 1 | 0x20000000;
/// Token capacity.
pub const TOKEN_CAPACITY: i32 = 32767;
/// Drop forward distance/z.
pub const DROP_FORWARD: f64 = 24.0;
pub const DROP_DOWN: f64 = 16.0;
/// Drop throw speed/up.
pub const DROP_SPEED: f64 = 100.0;
pub const DROP_UP: f64 = 300.0;
/// Drop trace mask.
pub const DROP_MASK: i32 = 1;

/// Owner effect.
pub fn has_effect(is_owner: bool) -> i32 {
    if is_owner {
        OWNER_EFFECT
    } else {
        0
    }
}

/// Dogtag: tag3 for the owner.
pub fn dog_tag(is_owner: bool) -> Option<&'static str> {
    if is_owner {
        Some("tag3")
    } else {
        None
    }
}

/// Damage change: 3/4 when neither combatant owns the token.
pub fn change_damage(is_owner_target: bool, is_owner_attacker: bool, damage: i32) -> i32 {
    if !is_owner_target && !is_owner_attacker {
        ((damage * 3) as f64 / 4.0).trunc() as i32
    } else {
        damage
    }
}

/// Means with the friendly bit stripped.
pub fn stripped_means(means: i32) -> i32 {
    means & !FRIENDLY_BIT
}

/// Sphere/gib or dead-attacker drop.
pub fn death_drops(means: i32, attacker_healthy: bool) -> bool {
    DROP_MEANS.contains(&stripped_means(means)) || !attacker_healthy
}

/// Bonus health: +200 to the maximum.
pub fn bonus_health(health: i32, maximum: i32) -> Option<i32> {
    if health < maximum {
        Some((health + BONUS_HEALTH).min(maximum))
    } else {
        None
    }
}

/// Token touchable delay.
pub fn touchable_delay(contents: i32) -> f64 {
    if (contents & 24) != 0 {
        TOUCHABLE_SPIKE
    } else {
        TOUCHABLE
    }
}

/// Drop origin: +24 forward, -16 z.
pub fn drop_origin(origin: [f64; 3], forward: [f64; 3]) -> [f64; 3] {
    [
        origin[0] + forward[0] * DROP_FORWARD,
        origin[1] + forward[1] * DROP_FORWARD,
        origin[2] + forward[2] * DROP_FORWARD - DROP_DOWN,
    ]
}

// ---------------------------------------------------------------------------
// Live lifecycle (`modes/tag.ts`): token ownership state machine.
// ---------------------------------------------------------------------------

/// Tag callbacks.
pub const TAG_THINK: &[&str] = &["Tag_Respawn", "Tag_MakeTouchable"];
pub const TAG_TOUCH: &[&str] = &["Tag_TouchItem"];
/// Tag classname + token model.
pub const TAG_CLASSNAME: &str = "dm_tag_token";
pub const TAG_TOKEN_MODEL: &str = "models/items/tagtoken/tris.md2";

/// Tag token state (TS `Q2Tag` fields).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TagState {
    pub token: Option<i32>,
    pub owner: Option<i32>,
    pub count: i32,
}

impl TagState {
    /// Score one kill: holder kills bump the streak (quad at 5), holder death
    /// transfers to the attacker or drops. Returns (score change, dropped, quad).
    pub fn score_kill(&mut self, attacker: i32, victim: i32, change: i32, means: i32, attacker_healthy: bool) -> (i32, bool, bool) {
        let attacker_owner = self.owner == Some(attacker);
        let victim_owner = self.owner == Some(victim);
        if !attacker_owner && !victim_owner {
            return (change, false, false);
        }
        if attacker_owner {
            self.count += 1;
            let quad = self.count >= KILLS_PER_QUAD;
            if quad {
                self.count = 0;
            }
            return (OWNER_KILL_SCORE, false, quad);
        }
        if death_drops(means, attacker_healthy) {
            self.owner = None;
            self.count = 0;
            return (OWNER_DEATH_SCORE, true, false);
        }
        self.owner = Some(attacker);
        self.count = 0;
        (OWNER_DEATH_SCORE, false, false)
    }
    /// Pick up the token.
    pub fn pickup(&mut self, player: i32) {
        self.owner = Some(player);
        self.count = 0;
    }
}

/// Tag drop on owner death: token spawns with effects + respawn timer.
pub fn tag_drop(dead: bool, is_owner: bool) -> bool {
    dead && is_owner
}

/// Token touchable delay (spike contents 3s, else 30s).
pub fn tag_touchable(contents: i32) -> f64 {
    touchable_delay(contents)
}

/// Drop velocity: forward*100, z 300.
pub fn drop_velocity(forward: [f64; 3]) -> [f64; 3] {
    [
        forward[0] * DROP_SPEED,
        forward[1] * DROP_SPEED,
        forward[2] * DROP_SPEED + DROP_UP,
    ]
}

// ---------------------------------------------------------------------------
// Executing state machines over host traits (`modes/tag.ts` `spawn` /
// `drop` / `Tag_Respawn` / `Tag_MakeTouchable` / `score` / `bonus` /
// `playerDeath`).
//
// HOST REMAINDER (documented, not faked): inventory give/consume,
// `items.spawn/touch/use`, `farthestSpawn` / `selectSpawn`, `trace`,
// `game.create|move|schedule|remove`, health/armor writes stay
// host-bound. Steps below are pure kernels over `TagHost` (now /
// point contents) and never invent a spawn location.
// ---------------------------------------------------------------------------

/// Tag host seam (`Q2GameServices` subset).
pub trait TagHost {
    fn now(&self) -> f64;
    fn point_contents(&self, point: [f64; 3]) -> i32;
}

/// Token respawn dispatch (`Tag_Respawn`): move to the farthest spawn,
/// else retry in 1s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagRespawnAction {
    /// Spot found: move the token there.
    Move,
    /// No spot: reschedule in 1s.
    Retry,
}

/// Respawn dispatch by spot presence.
pub fn tag_respawn_action(spot_present: bool) -> TagRespawnAction {
    if spot_present {
        TagRespawnAction::Move
    } else {
        TagRespawnAction::Retry
    }
}

/// Respawn retry interval (1.0).
pub fn tag_respawn_retry() -> f64 {
    1.0
}

/// Drop spec (`drop`): token spawnflags/effects/origin/velocity.
#[derive(Clone, Debug, PartialEq)]
pub struct TagDrop {
    pub spawnflags: i32,
    pub effects: i32,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub touchable_after: f64,
}

/// Drop spec: the host performs the trace + schedule(makeTouchable).
pub fn tag_drop_spec(origin: [f64; 3], forward: [f64; 3], contents: i32) -> TagDrop {
    TagDrop {
        spawnflags: DROP_SPAWNFLAGS,
        effects: TOKEN_EFFECTS,
        origin: drop_origin(origin, forward),
        velocity: drop_velocity(forward),
        touchable_after: tag_touchable(contents),
    }
}

/// `playerDeath` dispatch: drop only when the owner dies with a live token.
pub fn tag_death_action(token_present: bool, dead: bool, is_owner: bool) -> bool {
    token_present && tag_drop(dead, is_owner)
}

/// `score` outcome detail (change + drop + quad) is returned by
/// [`TagState::score_kill`]; this helper names the quad gate.
pub fn tag_quad_due(count: i32) -> bool {
    count >= KILLS_PER_QUAD
}

/// Token effects by ownership (owner bit 0x20000000).
pub fn tag_effects(is_owner: bool) -> i32 {
    has_effect(is_owner)
}

/// Spawn admission: `dm_tag_token` only, deathmatch-gated by the host.
pub fn tag_spawn_admits(classname: &str) -> bool {
    classname == TAG_CLASSNAME
}

/// Spawn spec (`spawn`): model/count/effects.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TagSpawn {
    pub classname: &'static str,
    pub model: &'static str,
    pub count: i32,
    pub effects: i32,
}

/// Token spawn spec.
pub fn tag_spawn() -> TagSpawn {
    TagSpawn {
        classname: TAG_CLASSNAME,
        model: TAG_TOKEN_MODEL,
        count: 1,
        effects: OWNER_EFFECT,
    }
}

/// Bonus health after a pickup/transfer (cap at the max).
pub fn tag_bonus_health(health: i32, maximum: i32) -> Option<i32> {
    bonus_health(health, maximum)
}

/// Bonus armor spawnflags (0x10000).
pub fn tag_bonus_armor_flags() -> i32 {
    BONUS_ARMOR_FLAGS
}

impl TagState {
    /// `playerDeath`: drop when the dead entity is the owner with a live token.
    pub fn should_drop_on_death(&self, dead_entity: i32) -> bool {
        tag_death_action(self.token.is_some(), true, self.owner == Some(dead_entity))
    }
    /// `pickup`: record the token and reset the streak.
    pub fn pickup_token(&mut self, token: i32, player: i32) {
        self.token = Some(token);
        self.owner = Some(player);
        self.count = 0;
    }
}

#[cfg(test)]
mod q2_tag_tests {
    use super::*;

    #[test]
    fn ownership() {
        assert_eq!(has_effect(true), 0x20000000);
        assert_eq!(has_effect(false), 0);
        assert_eq!(dog_tag(true), Some("tag3"));
        assert_eq!(dog_tag(false), None);
        assert_eq!(change_damage(false, false, 100), 75);
        assert_eq!(change_damage(true, false, 100), 100);
        assert_eq!(change_damage(false, true, 100), 100);
        assert_eq!(stripped_means(49 | FRIENDLY_BIT), 49);
        assert!(death_drops(49, true));
        assert!(death_drops(53, true));
        assert!(!death_drops(21, true));
        assert!(death_drops(21, false));
        assert_eq!(OWNER_KILL_SCORE, 3);
        assert_eq!(OWNER_DEATH_SCORE, 5);
        assert_eq!(KILLS_PER_QUAD, 5);
    }

    #[test]
    fn bonus_and_drops() {
        assert_eq!(bonus_health(50, 100), Some(100));
        assert_eq!(bonus_health(0, 200), Some(200));
        assert_eq!(bonus_health(100, 100), None);
        assert_eq!(touchable_delay(8), 3.0);
        assert_eq!(touchable_delay(16), 3.0);
        assert_eq!(touchable_delay(0), 30.0);
        assert_eq!(
            drop_origin([0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
            [24.0, 0.0, -16.0]
        );
        assert_eq!(drop_velocity([1.0, 0.0, 0.0]), [100.0, 0.0, 300.0]);
        assert_eq!(TOKEN_EFFECTS, 0x20000001);
        assert_eq!(TOKEN_CAPACITY, 32767);
        assert_eq!(BONUS_ARMOR_FLAGS, 0x10000);
        assert_eq!(DROP_MEANS, [49, 53, 54, 55]);
    }
}

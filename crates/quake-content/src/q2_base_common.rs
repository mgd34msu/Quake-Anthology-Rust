// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 base monster shared callbacks. Port of
//! `src/content/q2/base/monsters/common.ts`: the pure bounds/gib/skin
//! kernels, plus the live `MonsterContext` callbacks executed over
//! `Q2BaseCommonHost`. Gib throwing delegates to `crate::q2_gibs` and
//! muzzle offsets to `crate::q2_foundation_muzzle`, as in TS.

use crate::q2_gibs::{throw_gib, throw_head, GibOptions, Q2GibDirectorHost};

/// Humanoid bounds (min/max).
pub const HUMANOID_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]);
/// Corpse bounds (min/max): flattened humanoid.
pub const CORPSE_BOUNDS: ([f64; 3], [f64; 3]) = ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]);
/// Standard gib counts.
pub const STANDARD_BONES: i32 = 2;
pub const STANDARD_MEATS: i32 = 4;
pub const STANDARD_HEAD: &str = "models/objects/gibs/head2/tris.md2";
pub const STANDARD_BONE_MODEL: &str = "models/objects/gibs/bone/tris.md2";
pub const STANDARD_MEAT_MODEL: &str = "models/objects/gibs/sm_meat/tris.md2";
pub const STANDARD_SOUND: &str = "misc/udeath.wav";
/// Damaged skin: health below half max sets skin 1.
pub fn damaged_skin(health: f64, max_health: f64) -> bool {
    health < max_health / 2.0
}
/// Gib check: health at or below gib health.
pub fn standard_gib(health: f64, gib_health: f64) -> bool {
    health <= gib_health
}
/// Shot lead default (0) and damage skin threshold (max / 2).
pub const SHOT_LEAD: f64 = 0.0;
/// `sound(path, channel = 2, attenuation = 1)`: default sound channel.
pub const SOUND_CHANNEL: i32 = 2;
/// `sound(path, channel = 2, attenuation = 1)`: default attenuation.
pub const SOUND_ATTEN: f64 = 1.0;
/// `loopSound`: loop-start channel, volume, and attenuation.
pub const LOOP_SOUND_CHANNEL: i32 = 0;
/// `loopSound`: loop-start volume.
pub const LOOP_SOUND_VOLUME: f64 = 1.0;
/// `loopSound`: loop-start attenuation.
pub const LOOP_SOUND_ATTEN: f64 = 1.0;
/// `standardGib(..., attenuation = 1)`: default gib sound attenuation.
pub const STANDARD_GIB_ATTEN: f64 = 1.0;
/// `finishCorpse`: corpse server-flag bit.
pub const CORPSE_FLAG: i32 = 2;
/// `aliveEnemy`: an enemy body exists and its health is above 0.
pub fn alive_enemy(has_enemy: bool, health: f64) -> bool {
    has_enemy && health > 0.0
}
/// `finishCorpse`: `serverFlags |= 2`.
pub fn corpse_flags(flags: i32) -> i32 {
    flags | CORPSE_FLAG
}

// --- Live callbacks over `Q2BaseCommonHost` (`MonsterContext`) ---

/// `sound(...)` handler: `game.sound(entity, path, channel, 1, attenuation)`.
pub const SOUND_VOLUME: f64 = 1.0;
/// `standardGib`: gib sound channel (`game.sound(..., 2, 1, attenuation)`).
pub const STANDARD_GIB_CHANNEL: i32 = 2;
/// `standardGib`: gib sound volume.
pub const STANDARD_GIB_VOLUME: f64 = 1.0;
/// `damagedSkin`: skin written when health drops below half max.
pub const DAMAGED_SKIN: i32 = 1;
/// `muzzle`: emitted event kind.
pub const MONSTER_MUZZLEFLASH_KIND: &str = "monster-muzzleflash";
/// `explode`: emitted event kind.
pub const EFFECT_KIND: &str = "effect";
/// `explode`: emitted effect id.
pub const EXPLOSION_EFFECT: &str = "q2:explosion1";
/// `explode`: emitted effect count.
pub const EXPLOSION_COUNT: i32 = 1;
/// `explode`: emitted effect color.
pub const EXPLOSION_COLOR: i32 = 0;
/// `explode`: emitted effect direction (`{ x: 0, y: 0, z: 0 }`).
pub const EXPLOSION_DIRECTION: [f64; 3] = [0.0, 0.0, 0.0];
/// `loopSound`: emitted event kind.
pub const SOUND_KIND: &str = "sound";
/// `loopSound`: emitted `reliable` flag.
pub const LOOP_SOUND_RELIABLE: bool = false;
/// `loopSound`: emitted `loop` mode.
pub const LOOP_SOUND_MODE: &str = "start";
/// `finishCorpse`: `game.motion(entity, "toss")`.
pub const CORPSE_MOTION: &str = "toss";

/// `BodyState` view (`game.body` / `host.bodies.read`): the fields
/// `common.ts` and its `ai.ts` helpers read. Angles are
/// `[pitch, yaw, roll]` in degrees (TS `Vec3` x/y/z).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct BaseBody {
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub angles: [f64; 3],
}

/// `Q2Entity` view (`context.entity`): the fields `common.ts` reads
/// or writes (`skin` and `serverFlags` are written).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseMonsterEntity {
    /// `entity.actor.id`.
    pub actor: u32,
    /// `entity.enemy`.
    pub enemy: Option<u32>,
    /// `entity.maxHealth`.
    pub max_health: f64,
    /// `entity.skin`.
    pub skin: i32,
    /// `entity.serverFlags`.
    pub server_flags: i32,
    /// `entity.scale` (muzzle projection size on rerelease).
    pub scale: f64,
}

/// `MonsterState` view (`context.state`): the fields `common.ts`
/// reads or writes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseMonsterState {
    /// `state.gibHealth`.
    pub gib_health: f64,
    /// `state.dead`.
    pub dead: bool,
    /// `state.gibbed`.
    pub gibbed: bool,
    /// `state.corpse`.
    pub corpse: bool,
    /// `state.canTakeDamage`.
    pub can_take_damage: bool,
}

/// `DeathReaction` view (`contracts/world.ts`): only `damage` is
/// read by `common.ts` (passed to `throwGib` / `throwHead`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseDeathReaction {
    pub damage: f64,
}

/// `shot` / `forwardShot` result: `{ start, direction }`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaseShot {
    pub start: [f64; 3],
    pub direction: [f64; 3],
}

/// `standardGib` defaulted arguments (`bones = 2, meats = 4,
/// head = "models/objects/gibs/head2/tris.md2", attenuation = 1`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StandardGibArgs<'a> {
    pub bones: i32,
    pub meats: i32,
    pub head: &'a str,
    pub attenuation: f64,
}

impl Default for StandardGibArgs<'_> {
    fn default() -> Self {
        StandardGibArgs {
            bones: STANDARD_BONES,
            meats: STANDARD_MEATS,
            head: STANDARD_HEAD,
            attenuation: STANDARD_GIB_ATTEN,
        }
    }
}

/// Director/world seam for the live callbacks: the `Q2GameServices`
/// (`context.game`) surface `common.ts` touches, plus the gib director
/// seam (`throwGib` / `throwHead`, `gibs.ts`) it delegates to.
/// `edition_rerelease()` (`game.options.edition === "rerelease"`) is
/// inherited from `Q2GibDirectorHost`.
pub trait Q2BaseCommonHost: Q2GibDirectorHost {
    /// `game.host.combat.read(actor)?.health` (`None` when no combat
    /// record exists; `ai.ts` `health` coalesces it to 0).
    fn combat_health(&self, _actor: u32) -> Option<f64> {
        None
    }
    /// `game.body(entity)`: the shared body of a live entity.
    fn body(&self, _actor: u32) -> BaseBody {
        BaseBody::default()
    }
    /// `game.host.bodies.read(actor)`: `None` when no body exists.
    fn read_body(&self, actor: u32) -> Option<BaseBody> {
        Some(self.body(actor))
    }
    /// `game.monsterTarget(actor)?.viewHeight` (`None` when there is
    /// no target observation; `ai.ts` `enemyEye` then yields null).
    fn monster_target_view_height(&self, _actor: Option<u32>) -> Option<f64> {
        None
    }
    /// `game.sound(entity, path, channel, volume, attenuation)`.
    fn sound(&mut self, _actor: u32, _path: &str, _channel: i32, _volume: f64, _attenuation: f64) {}
    /// `context.setMove(name)`.
    fn set_move(&mut self, _actor: u32, _name: &str) {}
    /// `game.host.emit({ kind: "monster-muzzleflash", actor, flash,
    /// origin, direction })`.
    fn emit_muzzleflash(
        &mut self,
        _actor: u32,
        _flash: i32,
        _origin: [f64; 3],
        _direction: [f64; 3],
    ) {
    }
    /// `game.host.emit({ kind: "effect", effect, origin, direction,
    /// count, color })`.
    fn emit_effect(
        &mut self,
        _effect: &str,
        _origin: [f64; 3],
        _direction: [f64; 3],
        _count: i32,
        _color: i32,
    ) {
    }
    /// `game.host.emit({ kind: "sound", actor, origin, path, channel,
    /// volume, attenuation, reliable, loop })`.
    #[allow(clippy::too_many_arguments)]
    fn emit_loop_sound(
        &mut self,
        _actor: u32,
        _origin: [f64; 3],
        _path: &str,
        _channel: i32,
        _volume: f64,
        _attenuation: f64,
        _reliable: bool,
        _loop_mode: &str,
    ) {
    }
    /// `game.host.combat.setTraits(entity.actor, { canTakeDamage })`.
    fn set_can_take_damage(&mut self, _actor: u32, _can_take_damage: bool) {}
    /// `game.remove(entity)`.
    fn remove_entity(&mut self, _actor: u32) {}
    /// `game.move(entity, { bounds })`.
    fn move_bounds(&mut self, _actor: u32, _bounds: ([f64; 3], [f64; 3])) {}
    /// `game.motion(entity, kind)`.
    fn set_motion(&mut self, _actor: u32, _motion: &str) {}
    /// `game.cancel(entity)`.
    fn cancel_entity(&mut self, _actor: u32) {}
}

/// `add` (`foundation/fields.ts` = `add3Double`, `core/math.ts`).
fn vec_add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
/// `subtract` (`foundation/fields.ts` = `sub3Double`).
fn vec_subtract(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
/// `scale` (`foundation/fields.ts` = `scale3Double`).
fn vec_scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
/// `normalize` (`foundation/fields.ts` = `normalize3DoubleHypot`):
/// hypot-length normalization; a zero vector returns the input itself.
fn vec_normalize(a: [f64; 3]) -> [f64; 3] {
    let magnitude = a[0].hypot(a[1]).hypot(a[2]);
    if magnitude == 0.0 {
        a
    } else {
        vec_scale(a, 1.0 / magnitude)
    }
}

/// `angleVectorsRule(angles, "native")` forward/right axes
/// (`core/math.ts`): angles are `[pitch, yaw, roll]` in degrees,
/// converted with `deg * PI / 180`, without float32 rounding.
fn native_angle_vectors(angles: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let yaw = angles[1] * std::f64::consts::PI / 180.0;
    let pitch = angles[0] * std::f64::consts::PI / 180.0;
    let roll = angles[2] * std::f64::consts::PI / 180.0;
    let (sy, cy) = (yaw.sin(), yaw.cos());
    let (sp, cp) = (pitch.sin(), pitch.cos());
    let (sr, cr) = (roll.sin(), roll.cos());
    let forward = [cp * cy, cp * sy, -sp];
    let right = [-sr * sp * cy + cr * sy, -sr * sp * sy - cr * cy, -sr * cp];
    (forward, right)
}

/// `health(game, actor)` (`ai.ts`): a null actor or a missing
/// combat record reads as 0.
fn health_of(host: &dyn Q2BaseCommonHost, actor: Option<u32>) -> f64 {
    match actor {
        None => 0.0,
        Some(actor) => host.combat_health(actor).unwrap_or(0.0),
    }
}

/// `enemyBody(context)` (`ai.ts`): null when there is no enemy or
/// the enemy has no shared body.
fn enemy_body_of(host: &dyn Q2BaseCommonHost, entity: &BaseMonsterEntity) -> Option<BaseBody> {
    match entity.enemy {
        None => None,
        Some(enemy) => host.read_body(enemy),
    }
}

/// `enemyEye(context)` (`ai.ts`): enemy origin raised by the
/// observed view height; null without a body or an observation.
fn enemy_eye_of(host: &dyn Q2BaseCommonHost, entity: &BaseMonsterEntity) -> Option<[f64; 3]> {
    let body = enemy_body_of(host, entity)?;
    let view_height = host.monster_target_view_height(entity.enemy)?;
    Some([body.origin[0], body.origin[1], body.origin[2] + view_height])
}

/// `muzzleOffset(game.options.edition, flash)` (`muzzle.ts`): the
/// classic table unless the edition is rerelease. TS `recordAt`
/// throws on an out-of-range flash; matching the monster director
/// port, an unknown flash falls back to a zero offset.
fn muzzle_offset_vec(host: &dyn Q2BaseCommonHost, flash: i32) -> [f64; 3] {
    usize::try_from(flash)
        .ok()
        .and_then(|index| {
            crate::q2_foundation_muzzle::muzzle_offset(host.edition_rerelease(), index)
        })
        .map(|muzzle| [muzzle.0, muzzle.1, muzzle.2])
        .unwrap_or([0.0, 0.0, 0.0])
}

/// `projectFlash(context, offset)` (`ai.ts`) at the entity's own
/// body angles: origin plus forward/right offset components and an
/// unrotated z, scaled by `entity.scale` on rerelease only.
fn project_flash(
    host: &dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    offset: [f64; 3],
) -> [f64; 3] {
    let body = host.body(entity.actor);
    let (forward, right) = native_angle_vectors(body.angles);
    let size = if host.edition_rerelease() {
        entity.scale
    } else {
        1.0
    };
    vec_add(
        body.origin,
        vec_add(
            vec_scale(forward, offset[0] * size),
            vec_add(
                vec_scale(right, offset[1] * size),
                [0.0, 0.0, offset[2] * size],
            ),
        ),
    )
}

/// `projectFlash(context, muzzleOffset(edition, flash))`: the
/// `start` shared by `shot` and `forwardShot`.
fn flash_start(host: &dyn Q2BaseCommonHost, entity: &BaseMonsterEntity, flash: i32) -> [f64; 3] {
    project_flash(host, entity, muzzle_offset_vec(host, flash))
}

/// `move(name)` handler body: `context.setMove(name)`.
pub fn apply_move(host: &mut dyn Q2BaseCommonHost, entity: &BaseMonsterEntity, name: &str) {
    host.set_move(entity.actor, name);
}

/// `sound(path, channel = 2, attenuation = 1)` handler body:
/// `game.sound(entity, path, channel, 1, attenuation)`. Pass
/// `SOUND_CHANNEL` / `SOUND_ATTEN` for the TS defaults.
pub fn apply_sound(
    host: &mut dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    path: &str,
    channel: i32,
    attenuation: f64,
) {
    host.sound(entity.actor, path, channel, SOUND_VOLUME, attenuation);
}

/// `aliveEnemy(context)`: an enemy body exists and the enemy's
/// health is above 0.
pub fn alive_enemy_live(host: &dyn Q2BaseCommonHost, entity: &BaseMonsterEntity) -> bool {
    enemy_body_of(host, entity).is_some() && health_of(host, entity.enemy) > 0.0
}

/// `damagedSkin(context)`: below half max health, `entity.skin = 1`.
pub fn damaged_skin_live(host: &dyn Q2BaseCommonHost, entity: &mut BaseMonsterEntity) {
    if damaged_skin(health_of(host, Some(entity.actor)), entity.max_health) {
        entity.skin = DAMAGED_SKIN;
    }
}

/// `muzzle(context, flash, direction, origin)`: emit the
/// `monster-muzzleflash` event for this actor. Note the TS
/// parameter order: direction before origin.
pub fn muzzle(
    host: &mut dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    flash: i32,
    direction: [f64; 3],
    origin: [f64; 3],
) {
    host.emit_muzzleflash(entity.actor, flash, origin, direction);
}

/// `shot(context, flash, lead = 0)`: muzzle start and the
/// normalized direction to the lead-predicted enemy eye; `None`
/// without an enemy body or eye. Pass `SHOT_LEAD` for the
/// TS default lead.
pub fn shot(
    host: &dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    flash: i32,
    lead: f64,
) -> Option<BaseShot> {
    let enemy = enemy_body_of(host, entity)?;
    let eye = enemy_eye_of(host, entity)?;
    let start = flash_start(host, entity, flash);
    let direction = vec_normalize(vec_subtract(
        vec_add(eye, vec_scale(enemy.velocity, lead)),
        start,
    ));
    Some(BaseShot { start, direction })
}

/// `forwardShot(context, flash)`: muzzle start and the body's
/// native forward direction.
pub fn forward_shot(
    host: &dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    flash: i32,
) -> BaseShot {
    let start = flash_start(host, entity, flash);
    let (direction, _) = native_angle_vectors(host.body(entity.actor).angles);
    BaseShot { start, direction }
}

/// `standardGib(context, reaction, bones, meats, head, attenuation)`:
/// above gib health nothing happens; at or below it, play the gib
/// sound, throw the bone/meat gibs and the head with the reaction
/// damage, and mark the state dead and gibbed.
pub fn standard_gib_live(
    host: &mut dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    state: &mut BaseMonsterState,
    reaction: &BaseDeathReaction,
    args: StandardGibArgs<'_>,
) -> bool {
    if !standard_gib(health_of(host, Some(entity.actor)), state.gib_health) {
        return false;
    }
    host.sound(
        entity.actor,
        STANDARD_SOUND,
        STANDARD_GIB_CHANNEL,
        STANDARD_GIB_VOLUME,
        args.attenuation,
    );
    for _ in 0..args.bones {
        let _ = throw_gib(
            host,
            entity.actor,
            STANDARD_BONE_MODEL,
            reaction.damage,
            GibOptions::default(),
        );
    }
    for _ in 0..args.meats {
        let _ = throw_gib(
            host,
            entity.actor,
            STANDARD_MEAT_MODEL,
            reaction.damage,
            GibOptions::default(),
        );
    }
    let _ = throw_head(host, entity.actor, args.head, reaction.damage);
    state.dead = true;
    state.gibbed = true;
    true
}

/// `explode(context, path)`: death sound, `q2:explosion1` effect
/// at the body origin, mark dead, remove the entity. The sound
/// call passes only channel 2; volume/attenuation take the
/// `game.sound` implementation defaults (1/1).
pub fn explode(
    host: &mut dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    state: &mut BaseMonsterState,
    path: &str,
) {
    host.sound(entity.actor, path, SOUND_CHANNEL, SOUND_VOLUME, SOUND_ATTEN);
    let origin = host.body(entity.actor).origin;
    host.emit_effect(
        EXPLOSION_EFFECT,
        origin,
        EXPLOSION_DIRECTION,
        EXPLOSION_COUNT,
        EXPLOSION_COLOR,
    );
    state.dead = true;
    host.remove_entity(entity.actor);
}

/// `loopSound(context, path)`: emit a loop-start sound event at
/// the body origin (channel 0, volume 1, attenuation 1,
/// unreliable).
pub fn loop_sound(host: &mut dyn Q2BaseCommonHost, entity: &BaseMonsterEntity, path: &str) {
    let origin = host.body(entity.actor).origin;
    host.emit_loop_sound(
        entity.actor,
        origin,
        path,
        LOOP_SOUND_CHANNEL,
        LOOP_SOUND_VOLUME,
        LOOP_SOUND_ATTEN,
        LOOP_SOUND_RELIABLE,
        LOOP_SOUND_MODE,
    );
}

/// `beginDeath(context, reaction, path, animation, bones, meats)`:
/// a gib (with the standard head/attenuation) or an already-dead
/// state ends it; otherwise play the death sound, mark dead but
/// damageable (state and combat traits), and start the death
/// animation.
#[allow(clippy::too_many_arguments)]
pub fn begin_death(
    host: &mut dyn Q2BaseCommonHost,
    entity: &BaseMonsterEntity,
    state: &mut BaseMonsterState,
    reaction: &BaseDeathReaction,
    path: &str,
    animation: &str,
    bones: i32,
    meats: i32,
) {
    let args = StandardGibArgs {
        bones,
        meats,
        ..Default::default()
    };
    if standard_gib_live(host, entity, state, reaction, args) || state.dead {
        return;
    }
    host.sound(entity.actor, path, SOUND_CHANNEL, SOUND_VOLUME, SOUND_ATTEN);
    state.dead = true;
    state.can_take_damage = true;
    host.set_can_take_damage(entity.actor, true);
    host.set_move(entity.actor, animation);
}

/// `finishCorpse(context, bounds)`: mark the corpse, set the
/// corpse server flag, flatten to `bounds` (`CORPSE_BOUNDS` in
/// TS by default), switch to toss motion, and cancel thinks.
pub fn finish_corpse(
    host: &mut dyn Q2BaseCommonHost,
    entity: &mut BaseMonsterEntity,
    state: &mut BaseMonsterState,
    bounds: ([f64; 3], [f64; 3]),
) {
    state.corpse = true;
    entity.server_flags = corpse_flags(entity.server_flags);
    host.move_bounds(entity.actor, bounds);
    host.set_motion(entity.actor, CORPSE_MOTION);
    host.cancel_entity(entity.actor);
}

#[cfg(test)]
mod base_common_tests {
    use super::*;

    #[test]
    fn bounds_and_gibs() {
        assert_eq!(HUMANOID_BOUNDS, ([-16.0, -16.0, -24.0], [16.0, 16.0, 32.0]));
        assert_eq!(CORPSE_BOUNDS, ([-16.0, -16.0, -24.0], [16.0, 16.0, -8.0]));
        assert_eq!(STANDARD_BONES, 2);
        assert_eq!(STANDARD_MEATS, 4);
        assert_eq!(STANDARD_HEAD, "models/objects/gibs/head2/tris.md2");
        assert_eq!(STANDARD_SOUND, "misc/udeath.wav");
        assert!(damaged_skin(100.0, 240.0));
        assert!(!damaged_skin(200.0, 240.0));
        assert!(standard_gib(-60.0, -60.0));
        assert!(!standard_gib(0.0, -60.0));
        assert_eq!(SHOT_LEAD, 0.0);
        assert_eq!(SOUND_CHANNEL, 2);
        assert_eq!(SOUND_ATTEN, 1.0);
        assert_eq!(LOOP_SOUND_CHANNEL, 0);
        assert_eq!(LOOP_SOUND_VOLUME, 1.0);
        assert_eq!(LOOP_SOUND_ATTEN, 1.0);
        assert_eq!(STANDARD_GIB_ATTEN, 1.0);
        assert_eq!(CORPSE_FLAG, 2);
        assert!(alive_enemy(true, 1.0));
        assert!(!alive_enemy(true, 0.0));
        assert!(!alive_enemy(false, 10.0));
        assert_eq!(corpse_flags(0), 2);
        assert_eq!(corpse_flags(1), 3);
    }
}

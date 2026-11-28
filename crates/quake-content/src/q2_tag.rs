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
    /// TS `score`: gate on live token+owner; holder branch requires `change > 0`.
    pub fn score_kill(
        &mut self,
        attacker: i32,
        victim: i32,
        change: i32,
        means: i32,
        attacker_healthy: bool,
    ) -> (i32, bool, bool) {
        if self.token.is_none() || self.owner.is_none() {
            return (change, false, false);
        }
        let attacker_owner = self.owner == Some(attacker);
        let victim_owner = self.owner == Some(victim);
        if !attacker_owner && !victim_owner {
            return (change, false, false);
        }
        if attacker_owner {
            if change <= 0 {
                return (change, false, false);
            }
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

/// Drop velocity (`Drop_Item`): `VectorScale(forward, 100, vel); vel[2] = 300;`.
pub fn drop_velocity(forward: [f64; 3]) -> [f64; 3] {
    [forward[0] * DROP_SPEED, forward[1] * DROP_SPEED, DROP_UP]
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

// ---------------------------------------------------------------------------
// Live token orchestration (`modes/tag.ts` `Q2Tag` live layer).
//
// HOST REMAINDER (documented, not faked): `hooks.items.register/spawn/touch/use`,
// `hooks.selectSpawn` / `hooks.farthestSpawn`, `game.create|move|schedule|show|
// remove`, `host.inventory.give/consume`, `host.combat.read/setHealth`, `host.trace`,
// `host.playerViewState`, `host.pointContents` and `hooks.addScore` stay
// host-bound. Steps below are pure decision/spec kernels over the `TagState`
// ownership machine and never invent a spawn location or a trace result.
// ---------------------------------------------------------------------------

/// Tag token item registration (constructor `hooks.items.register`).
pub const TAG_ITEM_NAME: &str = "Tag Token";
/// Tag token icon.
pub const TAG_ITEM_ICON: &str = "i_tagtoken";
/// Tag token sound.
pub const TAG_ITEM_SOUND: &str = "items/pkup.wav";
/// Tag token rotate flag.
pub const TAG_ITEM_ROTATE: bool = true;
/// Tag token respawn (0 = never; token is re-spawned by `postSpawn`).
pub const TAG_ITEM_RESPAWN: i32 = 0;
/// Tag token quantity.
pub const TAG_ITEM_QUANTITY: i32 = 1;
/// Tag token coopStay.
pub const TAG_ITEM_COOP_STAY: bool = false;
/// Tag token droppable.
pub const TAG_ITEM_DROPPABLE: bool = false;
/// Tag token consoleGive.
pub const TAG_ITEM_CONSOLE_GIVE: &str = "forbidden";
/// Tag token item kind.
pub const TAG_ITEM_KIND: &str = "custom";
/// Tag token inventory id.
pub const TAG_TOKEN_ITEM: &str = "q2:dm_tag_token";
/// Quad inventory id used by the streak branch.
pub const TAG_QUAD_ITEM: &str = "q2:item_quad";
/// Bonus armor classname (`game.create("item_armor_body")`).
pub const TAG_ARMOR_CLASSNAME: &str = "item_armor_body";
/// Dropped token render flags.
pub const TAG_DROP_RENDER: i32 = 512;
/// Dropped token solid / motion.
pub const TAG_DROP_SOLID: &str = "trigger";
/// Dropped token motion.
pub const TAG_DROP_MOTION: &str = "toss";
/// Delay before `Tag_MakeTouchable` runs (drop `schedule(token, 1, …)`).
pub const TAG_MAKE_TOUCHABLE_DELAY: f64 = 1.0;
/// Dropped token bounds (±15).
pub const TAG_DROP_BOUNDS: [f64; 3] = [15.0, 15.0, 15.0];
/// Tag classname admitted by the live spawn leg.
pub const TAG_CLASSNAMES: &[&str] = &[TAG_CLASSNAME];

/// Tag spawn-point hooks seam (TS `Q2TagHooks::selectSpawn` / `farthestSpawn`).
/// Host provides the actual spawn selection; this file never invents a spot.
pub trait TagSpawnHooks {
    /// `selectSpawn` spot (origin + angles).
    fn select_spawn(&self) -> ([f64; 3], [f64; 3]);
    /// `farthestSpawn` spot origin, `None` forces a 1s retry.
    fn farthest_spawn(&self) -> Option<[f64; 3]>;
}

/// Tag checkpoint (`Q2Tag::capture` / `restore`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TagCheckpoint {
    pub token: Option<i32>,
    pub owner: Option<i32>,
    pub count: i32,
}

impl TagState {
    /// Capture the checkpoint (TS `capture`).
    pub fn capture(&self) -> TagCheckpoint {
        TagCheckpoint {
            token: self.token,
            owner: self.owner,
            count: self.count,
        }
    }
    /// Restore the checkpoint (TS `restore`): the host resolves saved actor ids to live ids.
    pub fn restore(&mut self, saved: &TagCheckpoint) {
        self.token = saved.token;
        self.owner = saved.owner;
        self.count = saved.count;
    }
    /// `ownerActor`.
    pub fn owner_actor(&self) -> Option<i32> {
        self.owner
    }
    /// `effects(actor)`.
    pub fn effects_for(&self, actor: i32) -> i32 {
        has_effect(self.owner == Some(actor))
    }
    /// `dogTag(actor)`.
    pub fn dog_tag_for(&self, actor: i32) -> Option<&'static str> {
        dog_tag(self.owner == Some(actor))
    }
    /// `changeDamage` via the pure kernel. TS compares `attacker !== this.owner`
    /// with `null` values: a `None` attacker matches only a `None` owner.
    pub fn change_damage_for(&self, target: i32, attacker: Option<i32>, damage: i32) -> i32 {
        let target_owner = self.owner == Some(target);
        let attacker_owner = self.owner == attacker;
        change_damage(target_owner, attacker_owner, damage)
    }
}

/// Tag token item definition (TS `hooks.items.register` row).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagItemDefinition {
    pub classname: &'static str,
    pub name: &'static str,
    pub icon: &'static str,
    pub model: &'static str,
    pub sound: &'static str,
    pub rotate: bool,
    pub respawn: i32,
    pub capacity: i32,
    pub quantity: i32,
    pub coop_stay: bool,
    pub droppable: bool,
    pub kind: &'static str,
    pub console_give: &'static str,
}

/// Tag token item registration.
pub fn tag_item_definition() -> TagItemDefinition {
    TagItemDefinition {
        classname: TAG_CLASSNAME,
        name: TAG_ITEM_NAME,
        icon: TAG_ITEM_ICON,
        model: TAG_TOKEN_MODEL,
        sound: TAG_ITEM_SOUND,
        rotate: TAG_ITEM_ROTATE,
        respawn: TAG_ITEM_RESPAWN,
        capacity: TOKEN_CAPACITY,
        quantity: TAG_ITEM_QUANTITY,
        coop_stay: TAG_ITEM_COOP_STAY,
        droppable: TAG_ITEM_DROPPABLE,
        kind: TAG_ITEM_KIND,
        console_give: TAG_ITEM_CONSOLE_GIVE,
    }
}

/// Live projectile registration row for the foundation (`q2_missionpack_ai` analogue).
pub fn tag_live_registrations() -> Vec<(&'static str, &'static str, &'static str, &'static str)> {
    vec![(TAG_CLASSNAME, "Tag_Respawn", "Tag_TouchItem", "")]
}

/// Whether a classname is the tag token.
pub fn is_tag_classname(classname: &str) -> bool {
    classname == TAG_CLASSNAME
}

/// Think callback kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagThinkKind {
    Respawn,
    MakeTouchable,
}

/// Think dispatch by name (TS `callbacks.think` keys).
pub fn tag_think_kind(name: &str) -> Option<TagThinkKind> {
    match name {
        "Tag_Respawn" => Some(TagThinkKind::Respawn),
        "Tag_MakeTouchable" => Some(TagThinkKind::MakeTouchable),
        _ => None,
    }
}

/// Touch callback kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagTouchKind {
    TouchItem,
}

/// Touch dispatch by name (TS `callbacks.touch` keys).
pub fn tag_touch_kind(name: &str) -> Option<TagTouchKind> {
    match name {
        "Tag_TouchItem" => Some(TagTouchKind::TouchItem),
        _ => None,
    }
}

/// Pickup plan (TS item `pickup` callback): record token/owner, give the
/// inventory id, then run a bonus. Host performs `inventory.give` + `bonus`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagPickupPlan {
    pub token: i32,
    pub owner: i32,
    pub give_item: &'static str,
    pub give_count: i32,
    pub bonus: bool,
}

/// Pickup plan for a token pickup.
pub fn tag_pickup_plan(token: i32, owner: i32) -> TagPickupPlan {
    TagPickupPlan {
        token,
        owner,
        give_item: TAG_TOKEN_ITEM,
        give_count: 1,
        bonus: true,
    }
}

/// Apply the pickup to the state (TS `pickup` writes).
pub fn tag_pickup_apply(state: &mut TagState, plan: &TagPickupPlan) {
    state.pickup_token(plan.token, plan.owner);
}

/// Bonus plan (TS `bonus`): health `+200` capped at the max, plus a body-armor
/// spawn (spawnflags 0x10000) that the host touches and removes when live.
/// Host performs the health write and the armor spawn/touch/remove.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TagBonusPlan {
    pub new_health: Option<i32>,
    pub armor_classname: &'static str,
    pub armor_spawnflags: i32,
}

/// Bonus plan for an entity with `health` / `max_health`.
pub fn tag_bonus_plan(health: i32, max_health: i32) -> TagBonusPlan {
    TagBonusPlan {
        new_health: bonus_health(health, max_health),
        armor_classname: TAG_ARMOR_CLASSNAME,
        armor_spawnflags: BONUS_ARMOR_FLAGS,
    }
}

/// Score orchestration outcome (TS `score` + `hooks.addScore`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagScoreOutcome {
    pub new_change: i32,
    pub dropped: bool,
    pub quad: bool,
    pub bonus_to_attacker: bool,
    pub transferred_owner: Option<i32>,
    pub add_score: i32,
}

/// Full `score` orchestration (TS `Q2Tag::score`): mutates the state via the
/// pure kernel and reports the host actions. Host performs inventory/self-item
/// writes (`q2:item_quad` give/use), the `drop` / `bonus` steps and the final
/// `addScore` call.
pub fn tag_score_plan(
    state: &mut TagState,
    attacker: i32,
    victim: i32,
    change: i32,
    means: i32,
    attacker_healthy: bool,
) -> TagScoreOutcome {
    let (new_change, dropped, quad) =
        state.score_kill(attacker, victim, change, means, attacker_healthy);
    // Transfer leg leaves owner == attacker with new_change == 5 and no drop;
    // holder-kill leg never produces 5, so this identifies the transfer exactly.
    let transferred_owner =
        if new_change == OWNER_DEATH_SCORE && !dropped && state.owner == Some(attacker) {
            Some(attacker)
        } else {
            None
        };
    let bonus = transferred_owner.is_some();
    TagScoreOutcome {
        new_change,
        dropped,
        quad,
        bonus_to_attacker: bonus,
        transferred_owner,
        add_score: new_change,
    }
}

/// Respawn outcome (TS `Tag_Respawn`): move to the farthest spot, or reschedule 1s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TagRespawnOutcome {
    Move { origin: [f64; 3] },
    Retry { delay: f64 },
}

/// Respawn dispatch by spot presence. Host performs `game.move` / `schedule`.
pub fn tag_respawn_plan(spot: Option<[f64; 3]>) -> TagRespawnOutcome {
    match tag_respawn_action(spot.is_some()) {
        TagRespawnAction::Move => TagRespawnOutcome::Move {
            origin: spot.unwrap_or([0.0; 3]),
        },
        TagRespawnAction::Retry => TagRespawnOutcome::Retry {
            delay: tag_respawn_retry(),
        },
    }
}

/// MakeTouchable outcome (TS `Tag_MakeTouchable`): set the touch and schedule
/// the respawn. Host performs the `entity.touch` write + `schedule`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TagMakeTouchablePlan {
    pub set_touch: &'static str,
    pub schedule_delay: Option<f64>,
    pub schedule_think: &'static str,
}

/// MakeTouchable plan: touch is always `Tag_TouchItem`; the respawn delay is
/// 3s for spike contents (bit 3) else 30s when a token is live.
pub fn tag_make_touchable_plan(contents: i32, token_present: bool) -> TagMakeTouchablePlan {
    let schedule_delay = if token_present {
        Some(tag_touchable(contents))
    } else {
        None
    };
    TagMakeTouchablePlan {
        set_touch: "Tag_TouchItem",
        schedule_delay,
        schedule_think: "Tag_Respawn",
    }
}

/// Touch plan (TS `touch`): delegate to the item `touch`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TagTouchPlan {
    pub delegate: bool,
}

/// Touch plan: always delegates to `hooks.items.touch`.
pub fn tag_touch_plan() -> TagTouchPlan {
    TagTouchPlan { delegate: true }
}

/// Full drop plan (TS `drop`): every field the host writes after `create`.
#[derive(Clone, Debug, PartialEq)]
pub struct TagDropPlan {
    pub spawnflags: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub owner: i32,
    pub origin: [f64; 3],
    pub velocity: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub solid: &'static str,
    pub motion: &'static str,
    pub make_touchable_delay: f64,
    pub touch: Option<&'static str>,
    pub show: bool,
}

/// Drop plan: token effects/render/owner/trace-derived origin+velocity and the
/// `show` + `schedule(makeTouchable)` steps. Host performs `create`, `items.spawn`,
/// `trace`, `move`, `solid`, `motion`, `show`, `schedule` and `inventory.consume`.
pub fn tag_drop_plan(origin: [f64; 3], forward: [f64; 3], owner: i32) -> TagDropPlan {
    TagDropPlan {
        spawnflags: DROP_SPAWNFLAGS,
        effects: TOKEN_EFFECTS,
        render_flags: TAG_DROP_RENDER,
        owner,
        origin: drop_origin(origin, forward),
        velocity: drop_velocity(forward),
        bounds_min: [
            -TAG_DROP_BOUNDS[0],
            -TAG_DROP_BOUNDS[1],
            -TAG_DROP_BOUNDS[2],
        ],
        bounds_max: TAG_DROP_BOUNDS,
        solid: TAG_DROP_SOLID,
        motion: TAG_DROP_MOTION,
        make_touchable_delay: TAG_MAKE_TOUCHABLE_DELAY,
        touch: None,
        show: true,
    }
}

/// Apply a drop to the state (TS `drop` writes count/owner/token). The host
/// calls this with the token id returned by `game.create`, after the
/// [`TagState::score_kill`] drop leg or the [`tag_death_plan`] drop decision.
pub fn tag_drop_apply(state: &mut TagState, new_token: i32) {
    state.count = 0;
    state.owner = None;
    state.token = Some(new_token);
}

/// Spawn outcome (TS `spawn`): ignore non-tag, remove outside deathmatch, else set the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagSpawnOutcome {
    Ignored,
    Removed,
    Spawned,
}

/// Spawn gate: classname admits, deathmatch decides removed vs spawned.
pub fn tag_spawn_outcome(classname: &str, deathmatch: bool) -> TagSpawnOutcome {
    if !tag_spawn_admits(classname) {
        TagSpawnOutcome::Ignored
    } else if !deathmatch {
        TagSpawnOutcome::Removed
    } else {
        TagSpawnOutcome::Spawned
    }
}

/// Spawn plan details when the token spawns (TS `spawn` writes). Host performs
/// `sourceCallbacks.register`, `items.spawn`, `effects |=`, `show` and the
/// token/count bookkeeping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TagSpawnPlan {
    pub classname: &'static str,
    pub model: &'static str,
    pub count: i32,
    pub effects: i32,
    pub register_callbacks: bool,
    pub show: bool,
}

/// Spawn plan (deathmatch token spawn).
pub fn tag_spawn_plan() -> TagSpawnPlan {
    TagSpawnPlan {
        classname: TAG_CLASSNAME,
        model: TAG_TOKEN_MODEL,
        count: 1,
        effects: OWNER_EFFECT,
        register_callbacks: true,
        show: true,
    }
}

/// Apply a deathmatch spawn to the state (TS `spawn` writes token/count).
pub fn tag_spawn_apply(state: &mut TagState, token: i32) {
    state.token = Some(token);
    state.count = 0;
}

/// PostSpawn decision (TS `postSpawn`): create when no tag token exists yet.
pub fn tag_post_spawn_should_create(token_exists: bool) -> bool {
    !token_exists
}

/// Death dispatch (TS `playerDeath` / `disconnect`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagDeathAction {
    Drop,
    Ignore,
}

/// Death dispatch for a dead entity id.
pub fn tag_death_plan(state: &TagState, dead_entity: i32) -> TagDeathAction {
    if state.should_drop_on_death(dead_entity) {
        TagDeathAction::Drop
    } else {
        TagDeathAction::Ignore
    }
}

/// Register the tag token classname into `Q2Foundation`
/// (`register_deathball_classnames` analogue; the think/touch rows are the
/// `Tag_Respawn` / `Tag_TouchItem` callbacks from `tag_live_registrations`).
pub fn register_tag_classnames<H: crate::q2_runtime::Q2Host>(
    foundation: &mut crate::q2_runtime::Q2Foundation<H>,
) {
    for classname in TAG_CLASSNAMES {
        foundation.register_classname(classname);
    }
}

/// Unified callbacks tuple (TS `callbacks` getter): think + touch names the host scheduler routes.
pub fn tag_callbacks() -> (Vec<&'static str>, Vec<&'static str>) {
    (TAG_THINK.to_vec(), TAG_TOUCH.to_vec())
}

// ---------------------------------------------------------------------------
// Live layer (`Q2Tag` in `modes/tag.ts`): token ownership, scoring, bonus,
// drop/respawn/touchable orchestration and spawn/post-spawn, driven through
// the shared [`Q2MpHost`] seam (the DeathballLive / CTF live pattern).
// Token/owner/count travel as [`ActorId`] fields; the pure kernels above
// (`death_drops`, `tag_quad_due`, `bonus_health`, `drop_origin`,
// `drop_velocity`, `tag_touchable`) carry the formulas.
//
// HOST REMAINDER (documented, not faked): `hooks.items.register` (the item
// catalog row; see `TAG_ITEM_*` / `tag_item_definition`),
// `items.spawn` for the token/armor bodies (the entity-visible write set —
// rotate effect, render 512, drop-to-floor think — is mirrored; the
// pickup-state/respawn binding stays with the host item authority, the
// `q2_ctf_techs::spawn` pattern), `items.touch` / `items.use` (armor grant,
// quad use), saved-actor resolution (`restore` takes the host-resolved
// token/owner), and the `selectSpawn` fallback (`None` skips creation).
// TS `trace` bounds have no `Q2MpHost::trace` counterpart; the drop bounds
// travel through `move_entity` instead (the CTF flag-drop pattern).
// ---------------------------------------------------------------------------

use crate::q2_callbacks::CallbackFamily;
use crate::q2_live_callbacks::Q2LiveCallbacks;
use crate::q2_mp_ctf::{vlen, vsub, Q2MpHost};
use quake_contracts::identity::ActorId;

/// Spawn render flags (the `items.spawn` render|=512 write for the rotate
/// custom item).
pub const TAG_SPAWN_RENDER: i32 = 512;

/// Whether a callback name belongs to the tag think set.
/// Mirrors `q2_deathball::is_deathball_think`.
pub fn is_tag_think(name: &str) -> bool {
    TAG_THINK.contains(&name)
}

/// Whether a callback name belongs to the tag touch set.
/// Mirrors `q2_deathball::is_deathball_touch`.
pub fn is_tag_touch(name: &str) -> bool {
    TAG_TOUCH.contains(&name)
}

/// Register the tag callbacks (TS `callbacks` getter via
/// `game.sourceCallbacks.register(this.callbacks)`, `tag.ts:178`).
/// The live path registers through `host.register_callbacks()` inside
/// `spawn`; this registry-direct form serves hosts without the live
/// `Q2MpHost`. Idempotent: re-registering the same names is `Ok`.
pub fn register_tag_live(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
    for name in TAG_THINK {
        registry.register_family(CallbackFamily::Think, &[(*name, *name)])?;
    }
    for name in TAG_TOUCH {
        registry.register_family(CallbackFamily::Touch, &[(*name, *name)])?;
    }
    Ok(())
}

/// `Q2Tag` live class (`modes/tag.ts`).
#[derive(Clone, Debug)]
pub struct TagLive {
    token: Option<ActorId>,
    owner: Option<ActorId>,
    count: i32,
}

impl Default for TagLive {
    fn default() -> Self {
        Self::new()
    }
}

impl TagLive {
    pub fn new() -> Self {
        Self {
            token: None,
            owner: None,
            count: 0,
        }
    }

    /// `token` actor.
    pub fn token_actor(&self) -> Option<&ActorId> {
        self.token.as_ref()
    }

    /// `ownerActor`.
    pub fn owner_actor(&self) -> Option<&ActorId> {
        self.owner.as_ref()
    }

    /// `count` (owner kill streak).
    pub fn count(&self) -> i32 {
        self.count
    }

    /// TS `callbacks` getter (see [`register_tag_live`]): think names the
    /// host scheduler routes.
    pub fn think_callbacks() -> &'static [&'static str] {
        TAG_THINK
    }

    /// TS `callbacks` getter (see [`register_tag_live`]): touch names the
    /// host scheduler routes.
    pub fn touch_callbacks() -> &'static [&'static str] {
        TAG_TOUCH
    }

    /// Register the tag callbacks (TS `callbacks` getter):
    /// [`register_tag_live`]. The live path registers through
    /// `host.register_callbacks()` inside `spawn`
    /// (`game.sourceCallbacks.register`, `tag.ts:178`); this
    /// registry-direct form serves hosts without the live `Q2MpHost`.
    pub fn register(registry: &mut Q2LiveCallbacks) -> Result<(), String> {
        register_tag_live(registry)
    }

    /// `capture`: snapshot token/owner slots plus the streak.
    pub fn capture(&self) -> TagCheckpoint {
        TagCheckpoint {
            token: self.token.as_ref().map(|actor| actor.slot() as i32),
            owner: self.owner.as_ref().map(|actor| actor.slot() as i32),
            count: self.count,
        }
    }

    /// `restore`: the host resolves `saved.token` / `saved.owner`
    /// (`resolveSaved` / `referenceSaved`) and passes the live actors;
    /// the streak applies directly.
    pub fn restore(
        &mut self,
        saved: &TagCheckpoint,
        token: Option<ActorId>,
        owner: Option<ActorId>,
    ) {
        self.token = token;
        self.owner = owner;
        self.count = saved.count;
    }

    /// `effects(actor)`.
    pub fn effects(&self, actor: &ActorId) -> i32 {
        has_effect(self.owner.as_ref() == Some(actor))
    }

    /// `dogTag(actor)`.
    pub fn dog_tag(&self, actor: &ActorId) -> Option<&'static str> {
        dog_tag(self.owner.as_ref() == Some(actor))
    }

    /// `changeDamage` via the pure kernel (the DeathballLive
    /// `change_damage` analogue; a `None` attacker matches only a
    /// missing owner).
    pub fn change_damage(&self, target: &ActorId, attacker: Option<&ActorId>, damage: i32) -> i32 {
        let target_owner = self.owner.as_ref() == Some(target);
        let attacker_owner = self.owner.as_ref() == attacker;
        change_damage(target_owner, attacker_owner, damage)
    }

    /// `selectSpawn` (`hooks.selectSpawn` analog): the farthest
    /// deathmatch spot. `None` defers to the host fallback (the
    /// DeathballLive `select_spawn` pattern).
    pub fn select_spawn(&self, host: &impl Q2MpHost) -> Option<([f64; 3], [f64; 3])> {
        let spot = farthest_deathmatch(host)?;
        let body = host.entity(&spot)?;
        Some((body.origin, body.angles))
    }

    /// `spawn`: classname gate, deathmatch gate, token setup.
    pub fn spawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) -> bool {
        let Some(snapshot) = host.entity(actor) else {
            return false;
        };
        if !tag_spawn_admits(&snapshot.classname) {
            return false;
        }
        if !host.deathmatch_mode() {
            host.remove(actor);
            return true;
        }
        host.register_callbacks();
        self.token = Some(actor.clone());
        self.count = 0;
        host.set_model(actor, TAG_TOKEN_MODEL);
        host.set_count(actor, 1);
        // `items.spawn` entity-visible writes (rotate effect + render
        // 512 + drop-to-floor think); the pickup-state binding stays
        // host-bound (see the section HOST REMAINDER).
        let effects = host.entity(actor).map(|s| s.effects).unwrap_or(0);
        host.set_effects(actor, effects | TOKEN_EFFECTS);
        let render = host.entity(actor).map(|s| s.render_flags).unwrap_or(0);
        host.set_render_flags(actor, render | TAG_SPAWN_RENDER);
        host.schedule(
            actor,
            host.frame_seconds() * 2.0,
            crate::q2_base_items::THINK_DROP_TO_FLOOR,
        );
        host.show(actor);
        true
    }

    /// `postSpawn`: create the token at the farthest spot unless one
    /// already exists.
    pub fn post_spawn(&mut self, host: &mut impl Q2MpHost) {
        if !host.find_classname(TAG_CLASSNAME).is_empty() {
            return;
        }
        let Some(spot) = self.select_spawn(host) else {
            return;
        };
        let token = host.create(TAG_CLASSNAME);
        host.set_origin(&token, spot.0);
        host.set_angles(&token, spot.1);
        host.set_velocity(&token, [0.0, 0.0, 0.0]);
        self.spawn(host, &token);
    }

    /// Think dispatch (`callbacks.think`). Unknown names `false`.
    pub fn think_dispatch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        actor: &ActorId,
    ) -> bool {
        match name {
            "Tag_Respawn" => {
                self.respawn(host, actor);
                true
            }
            "Tag_MakeTouchable" => {
                self.make_touchable(host, actor);
                true
            }
            _ => false,
        }
    }

    /// Touch dispatch (`callbacks.touch`). Unknown names `false`.
    pub fn touch_dispatch(
        &mut self,
        host: &mut impl Q2MpHost,
        name: &str,
        actor: &ActorId,
        other: &ActorId,
    ) -> bool {
        match name {
            "Tag_TouchItem" => {
                self.touch(host, actor, other);
                true
            }
            _ => false,
        }
    }

    /// `Tag_Respawn`: move the token to the farthest spawn, else retry in
    /// 1s.
    fn respawn(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        match farthest_deathmatch(host) {
            Some(spot) => {
                let origin = host.entity(&spot).map(|s| s.origin).unwrap_or([0.0; 3]);
                host.set_origin(actor, origin);
            }
            None => host.schedule(actor, 1.0, "Tag_Respawn"),
        }
    }

    /// `Tag_MakeTouchable`: the token becomes touchable and respawns 3s
    /// (spike contents) or 30s later.
    fn make_touchable(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        host.set_touch(actor, Some("Tag_TouchItem"));
        let Some(token) = self.token.clone() else {
            return;
        };
        if host.entity(&token).is_none() {
            return;
        }
        let origin = host.entity(actor).map(|s| s.origin).unwrap_or([0.0; 3]);
        let delay = tag_touchable(host.point_contents(origin));
        host.schedule(&token, delay, "Tag_Respawn");
    }

    /// `Tag_TouchItem` (the TS `touch` delegation): gated on a living
    /// player, then the token pickup.
    fn touch(&mut self, host: &mut impl Q2MpHost, actor: &ActorId, other: &ActorId) -> bool {
        if !host.is_player(other) || host.health(other) < 1 {
            return false;
        }
        self.pickup(host, actor, other)
    }

    /// Token `pickup` (TS item `pickup` callback): record token/owner,
    /// give the token item, then run the bonus.
    pub fn pickup(&mut self, host: &mut impl Q2MpHost, token: &ActorId, player: &ActorId) -> bool {
        self.token = Some(token.clone());
        self.owner = Some(player.clone());
        self.count = 0;
        host.inventory_give(player, TAG_TOKEN_ITEM, 1);
        if host.entity(player).is_some() {
            self.bonus(host, player);
        }
        // Item-authority pickup binding (host remainder): the picked-up
        // token leaves the world (the runes `pickup` tail).
        host.set_visible(token, false);
        host.set_solid(token, "none");
        host.cancel(token);
        host.set_motion(token, "stationary");
        host.set_velocity(token, [0.0, 0.0, 0.0]);
        host.show(token);
        host.pickup_emit(player, TAG_TOKEN_ITEM, TAG_ITEM_NAME, TAG_ITEM_ICON);
        host.entity_sound(player, TAG_ITEM_SOUND, 3, 1.0, 1);
        true
    }

    /// `bonus`: heal to the max (+200 cap) and flash a body-armor spawn.
    /// The armor `items.spawn`/`touch` grant stays host-bound (see the
    /// section HOST REMAINDER); the create/spawnflags/cleanup mirrors TS.
    fn bonus(&mut self, host: &mut impl Q2MpHost, actor: &ActorId) {
        let health = host.health(actor);
        let max_health = host.entity(actor).map(|s| s.max_health).unwrap_or(0.0) as i32;
        let maximum = if max_health == 0 { 100 } else { max_health };
        if let Some(new_health) = bonus_health(health, maximum) {
            host.set_health(actor, new_health);
        }
        let armor = host.create(TAG_ARMOR_CLASSNAME);
        let flags = host.entity(&armor).map(|s| s.spawnflags).unwrap_or(0);
        host.set_spawnflags(&armor, flags | BONUS_ARMOR_FLAGS);
        if host.is_live(&armor) {
            host.remove(&armor);
        }
    }

    /// `score`: holder kills bump the streak (quad at 5), holder death
    /// transfers to the attacker or drops, then the shared score add.
    pub fn score(
        &mut self,
        host: &mut impl Q2MpHost,
        attacker: &ActorId,
        victim: &ActorId,
        change: i32,
        means: i32,
    ) {
        let mut new_change = change;
        if self.token.is_some() && self.owner.is_some() {
            let attacker_owner = self.owner.as_ref() == Some(attacker);
            let victim_owner = self.owner.as_ref() == Some(victim);
            if attacker_owner && change > 0 {
                self.count += 1;
                if tag_quad_due(self.count) {
                    host.inventory_give(attacker, TAG_QUAD_ITEM, 1);
                    // `hooks.items.use(q2:item_quad)`: no `Q2MpHost` seam.
                    self.count = 0;
                }
                new_change = OWNER_KILL_SCORE;
            } else if victim_owner && !attacker_owner {
                new_change = OWNER_DEATH_SCORE;
                let healthy = host.health(attacker) > 0;
                if death_drops(means, healthy) {
                    self.drop(host, victim);
                } else {
                    self.bonus(host, attacker);
                    self.owner = Some(attacker.clone());
                    self.count = 0;
                }
            }
        }
        host.add_score(attacker, new_change);
    }

    /// `drop`: toss the token forward from the owner on a touchable
    /// clock. The drop `items.spawn` write set is subsumed by the
    /// explicit assignments below (host remainder; the CTF flag-drop
    /// pattern carries bounds through `move_entity`).
    pub fn drop(&mut self, host: &mut impl Q2MpHost, entity: &ActorId) {
        self.count = 0;
        self.owner = None;
        let token = host.create(TAG_CLASSNAME);
        self.token = Some(token.clone());
        host.set_spawnflags(&token, DROP_SPAWNFLAGS);
        host.set_effects(&token, TOKEN_EFFECTS);
        host.set_render_flags(&token, TAG_DROP_RENDER);
        host.set_owner(&token, Some(entity));
        host.set_touch(&token, None);
        let origin = host.entity(entity).map(|s| s.origin).unwrap_or([0.0; 3]);
        let forward = crate::q2_entities::movedir(host.player_view_angles(entity));
        let end = drop_origin(origin, forward);
        let trace_end = host.trace(origin, end, Some(entity), DROP_MASK).end;
        let velocity = drop_velocity(forward);
        host.move_entity(
            &token,
            trace_end,
            velocity,
            [
                -TAG_DROP_BOUNDS[0],
                -TAG_DROP_BOUNDS[1],
                -TAG_DROP_BOUNDS[2],
            ],
            TAG_DROP_BOUNDS,
        );
        host.set_solid(&token, TAG_DROP_SOLID);
        host.set_motion(&token, TAG_DROP_MOTION);
        host.show(&token);
        host.schedule(&token, TAG_MAKE_TOUCHABLE_DELAY, "Tag_MakeTouchable");
        host.inventory_consume(entity, TAG_TOKEN_ITEM, 1);
    }

    /// `playerDeath`: the owner drops the token.
    pub fn player_death(&mut self, host: &mut impl Q2MpHost, entity: &ActorId) {
        if self.token.is_some() && self.owner.as_ref() == Some(entity) {
            self.drop(host, entity);
        }
    }

    /// `disconnect` (TS `disconnect` delegates to `playerDeath`).
    pub fn disconnect(&mut self, host: &mut impl Q2MpHost, entity: &ActorId) {
        self.player_death(host, entity);
    }
}

/// Farthest deathmatch spot from the players (`hooks.farthestSpawn` /
/// `hooks.selectSpawn` analog): the `info_player_deathmatch` spot whose
/// nearest-player distance is largest (the `q2_ctf_runtime` ranked pick).
fn farthest_deathmatch(host: &impl Q2MpHost) -> Option<ActorId> {
    let starts = host.find_classname("info_player_deathmatch");
    if starts.is_empty() {
        return None;
    }
    let mut ranked: Vec<(ActorId, f64)> = starts
        .iter()
        .map(|id| (id.clone(), tag_spawn_distance(host, id)))
        .collect();
    ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
    ranked.into_iter().next().map(|(id, _)| id)
}

/// Spawn distance (`q2PlayersRange`): nearest living player to a spot
/// (the DeathballLive `spawn_distance` helper).
fn tag_spawn_distance(host: &impl Q2MpHost, spot: &ActorId) -> f64 {
    let spot_origin = host.entity(spot).map(|s| s.origin).unwrap_or([0.0; 3]);
    let mut closest: f64 = 9999999.0;
    for player in host.players() {
        if host.health(&player) <= 0 {
            continue;
        }
        if let Some(body) = host.entity(&player) {
            closest = closest.min(vlen(vsub(body.origin, spot_origin)));
        }
    }
    closest
}

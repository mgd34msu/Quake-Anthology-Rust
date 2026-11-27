// NEEDS-LIB-REGISTRATION
// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monster followers: `Q2PathFollower` / `Q2CombatFollower` interfaces,
//! their native (director-backed) and external (authored-entry) forms, the
//! `touchPathCorner` / `touchCombatPoint` orchestration from
//! `src/content/q2/foundation/monsters/index.ts` (native context or the
//! external authored follower, plus the `setRoute` live form the external
//! advance delegates to), and the `runAi` orchestration dispatch from
//! `src/content/q2/foundation/monsters/ai.ts` over `Q2MonsterDirector`.
//!
//! Actor ids are `u32` (director `Q2MonsterHost` ids), Vec3 is `[f64; 3]`.
//! Displacement, traces and entity writes stay behind the host seams; this
//! module only orders the follower/run-AI decisions.

use crate::q2_missionpack_live_ai::is_live_ai;
use crate::q2_monster_ai::{
    change_yaw_target, charge_sidestep_distance, charge_slide_side, facing_ideal,
    monster_solid_mask,
};
use crate::q2_monster_director::{AttackState, Q2MonsterDirector, Q2MonsterHost};

// ---------------------------------------------------------------------------
// Follower interfaces (`index.ts` `Q2PathFollower` / `Q2CombatFollower`)
// ---------------------------------------------------------------------------

/// Path follower (`Q2PathFollower`): `actor` is the touched monster
/// (`OwnedActor`), `move_target` / `enemy` read live state, `advance`
/// continues the route at a `path_corner` (`name` is the next
/// `targetname`, `goal` the next corner, `pause_until` the resume clock).
pub trait Q2PathFollower {
    fn actor(&self) -> u32;
    fn move_target(&self, director: &Q2MonsterDirector) -> Option<u32>;
    fn enemy(&self, director: &Q2MonsterDirector) -> Option<u32>;
    fn advance(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        name: &str,
        goal: Option<u32>,
        pause_until: f64,
    );
}

/// Combat follower (`Q2CombatFollower`): `move_target` / `enemy` /
/// `old_enemy` / `activator` reads, `walking` locomotion gate,
/// `advance` continues at a `point_combat` (`target` is the next `target`
/// name, `goal` the picked actor, `move_target` the pursue goal),
/// `hold` parks on the point, `finish` leaves it.
pub trait Q2CombatFollower {
    fn move_target(&self, director: &Q2MonsterDirector) -> Option<u32>;
    fn enemy(&self, director: &Q2MonsterDirector) -> Option<u32>;
    fn old_enemy(&self, director: &Q2MonsterDirector) -> Option<u32>;
    fn activator(&self, director: &Q2MonsterDirector) -> Option<u32>;
    fn walking(&self, director: &Q2MonsterDirector) -> bool;
    fn advance(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        target: &str,
        goal: Option<u32>,
        move_target: Option<u32>,
    );
    fn hold(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        rerelease: bool,
    );
    fn finish(&mut self, director: &mut Q2MonsterDirector);
}

// ---------------------------------------------------------------------------
// Native (context-backed) followers: the `index.ts` closures over
// `MonsterContext` / `Q2Entity` + `MonsterState`.
// ---------------------------------------------------------------------------

/// Native path follower: the `touchPathCorner` closure for actors the
/// director tracks. Reads/writes go through the director each call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativePathFollower {
    pub actor: u32,
}

impl Q2PathFollower for NativePathFollower {
    fn actor(&self) -> u32 {
        self.actor
    }

    fn move_target(&self, director: &Q2MonsterDirector) -> Option<u32> {
        director.get(self.actor).and_then(|m| m.move_target)
    }

    fn enemy(&self, director: &Q2MonsterDirector) -> Option<u32> {
        director.get(self.actor).and_then(|m| m.enemy)
    }

    fn advance(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        _name: &str,
        goal: Option<u32>,
        pause_until: f64,
    ) {
        // `entity.goal = state.moveTarget = goal`; a nonzero resume clock
        // parks (`pauseTime = pauseUntil; stand()`), otherwise face the
        // goal (`idealYaw`) and leave `pauseTime` untouched.
        if let Some(m) = director.get_mut(self.actor) {
            m.move_target = goal;
            if pause_until != 0.0 {
                m.pause_time = pause_until;
            }
        }
        if pause_until != 0.0 {
            director.set_stand(self.actor, host);
        } else if let Some(target) = goal {
            let yaw = yaw_to(host.origin(self.actor), host.origin(target));
            if let Some(m) = director.get_mut(self.actor) {
                m.ideal_yaw = yaw;
            }
        }
    }
}

/// Native combat follower: the `touchCombatPoint` closure. `walking` is
/// the `locomotion === "walk"` snapshot gate for the park branch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeCombatFollower {
    pub actor: u32,
    pub walking: bool,
}

impl NativeCombatFollower {
    /// `walking: state.locomotion === "walk"` at construction time.
    pub fn new(actor: u32, walking: bool) -> Self {
        Self { actor, walking }
    }
}

impl Q2CombatFollower for NativeCombatFollower {
    fn move_target(&self, director: &Q2MonsterDirector) -> Option<u32> {
        director.get(self.actor).and_then(|m| m.move_target)
    }

    fn enemy(&self, director: &Q2MonsterDirector) -> Option<u32> {
        director.get(self.actor).and_then(|m| m.enemy)
    }

    fn old_enemy(&self, director: &Q2MonsterDirector) -> Option<u32> {
        director.get(self.actor).and_then(|m| m.old_enemy)
    }

    fn activator(&self, director: &Q2MonsterDirector) -> Option<u32> {
        // `entity.activator` has no director field; the host seam is the
        // summon/activation record. No seam: report none.
        let _ = director;
        None
    }

    fn walking(&self, _director: &Q2MonsterDirector) -> bool {
        self.walking
    }

    fn advance(
        &mut self,
        director: &mut Q2MonsterDirector,
        _host: &mut dyn Q2MonsterHost,
        target: &str,
        _goal: Option<u32>,
        move_target: Option<u32>,
    ) {
        // `entity.target = target; entity.goal = goal;
        //  state.moveTarget = moveTarget` — the director conflates
        // goal/moveTarget, so both land on `move_target`.
        if let Some(m) = director.get_mut(self.actor) {
            m.combat_target = target.to_string();
            m.move_target = move_target;
        }
    }

    fn hold(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        rerelease: bool,
    ) {
        // `pauseTime = now + 1e8; standGround = true;
        //  if rerelease { reachedHoldCombat; thirdEye } ; stand()`.
        if let Some(m) = director.get_mut(self.actor) {
            m.pause_time = host.now() + PATH_IDLE;
            m.stand_ground = true;
            if rerelease {
                m.reached_hold = true;
                m.third_eye = true;
            }
        }
        director.set_stand(self.actor, host);
    }

    fn finish(&mut self, director: &mut Q2MonsterDirector) {
        // `entity.target = ""; if (!reachedHoldCombat) {
        //  moveTarget = null; entity.goal = enemy }; combatPoint = false`.
        // The director conflates goal/moveTarget, so the enemy pursuit
        // goal lands on `move_target`.
        if let Some(m) = director.get_mut(self.actor) {
            m.combat_target = String::new();
            if !m.reached_hold {
                m.move_target = m.enemy;
            }
            m.combat_point = false;
        }
    }
}

// ---------------------------------------------------------------------------
// External (authored-entry) followers: the `monster-runtime.ts`
// `q2PathFollower` / `q2CombatFollower` views over `AuthoredMonster`.
// ---------------------------------------------------------------------------

/// Authored-route entry subset the external followers mutate
/// (`monster-runtime.ts` `AuthoredMonster`): route name/goal, combat
/// target/goal, stand ground, plus behaviour snapshots for the
/// enemy/oldEnemy/activator reads.
#[derive(Clone, Debug, PartialEq)]
pub struct AuthoredRouteEntry {
    pub actor: u32,
    pub route: String,
    pub route_goal: Option<u32>,
    pub route_resolved: bool,
    pub target: String,
    pub combat_goal: Option<u32>,
    pub stand_ground: bool,
    pub enemy: Option<u32>,
    pub old_enemy: Option<u32>,
    pub activator: Option<u32>,
}

impl AuthoredRouteEntry {
    pub fn new(actor: u32) -> Self {
        Self {
            actor,
            route: String::new(),
            route_goal: None,
            route_resolved: false,
            target: String::new(),
            combat_goal: None,
            stand_ground: false,
            enemy: None,
            old_enemy: None,
            activator: None,
        }
    }
}

/// External path follower: `actor`, `move_target = entry.routeGoal`,
/// `enemy = behavior.enemy(actor)`. `advance` stores the route name/goal
/// (`routeResolved = true`) then `setRoute`.
pub struct ExternalPathFollower<'a> {
    pub entry: &'a mut AuthoredRouteEntry,
}

impl Q2PathFollower for ExternalPathFollower<'_> {
    fn actor(&self) -> u32 {
        self.entry.actor
    }

    fn move_target(&self, _director: &Q2MonsterDirector) -> Option<u32> {
        self.entry.route_goal
    }

    fn enemy(&self, _director: &Q2MonsterDirector) -> Option<u32> {
        self.entry.enemy
    }

    fn advance(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        name: &str,
        goal: Option<u32>,
        pause_until: f64,
    ) {
        self.entry.route = name.to_string();
        self.entry.route_goal = goal;
        self.entry.route_resolved = true;
        // `behavior.setRoute` delegates to `Q2Monsters.setRoute`.
        set_route_live(director, self.entry.actor, goal, pause_until, host);
    }
}

/// External combat follower: `move_target = entry.combatGoal`,
/// `walking = true` (the authored behaviour always walks), `advance`
/// stores `target`/`move_target`, `hold` sets `standGround`, `finish`
/// clears both.
pub struct ExternalCombatFollower<'a> {
    pub entry: &'a mut AuthoredRouteEntry,
}

impl Q2CombatFollower for ExternalCombatFollower<'_> {
    fn move_target(&self, _director: &Q2MonsterDirector) -> Option<u32> {
        self.entry.combat_goal
    }

    fn enemy(&self, _director: &Q2MonsterDirector) -> Option<u32> {
        self.entry.enemy
    }

    fn old_enemy(&self, _director: &Q2MonsterDirector) -> Option<u32> {
        self.entry.old_enemy
    }

    fn activator(&self, _director: &Q2MonsterDirector) -> Option<u32> {
        self.entry.activator
    }

    fn walking(&self, _director: &Q2MonsterDirector) -> bool {
        true
    }

    fn advance(
        &mut self,
        _director: &mut Q2MonsterDirector,
        _host: &mut dyn Q2MonsterHost,
        target: &str,
        _goal: Option<u32>,
        move_target: Option<u32>,
    ) {
        // `_goal` is ignored (the authored entry keeps no goal field).
        self.entry.target = target.to_string();
        self.entry.combat_goal = move_target;
    }

    fn hold(
        &mut self,
        _director: &mut Q2MonsterDirector,
        _host: &mut dyn Q2MonsterHost,
        _rerelease: bool,
    ) {
        self.entry.stand_ground = true;
    }

    fn finish(&mut self, _director: &mut Q2MonsterDirector) {
        self.entry.target = String::new();
        self.entry.combat_goal = None;
    }
}

/// `Q2Monsters.setRoute` live form (`index.ts`): `goal = moveTarget =
/// goal`, `pauseTime = pauseUntil`, park (`stand`) when the route ends or
/// the resume clock is still ahead, otherwise `walk`; face the goal when
/// it has a body. The director's bare `set_route` only stores goal/pause,
/// so the locomotion commit lives here. Untracked actors are a no-op (TS
/// throws; the external follower only reaches tracked behavior actors).
pub fn set_route_live(
    director: &mut Q2MonsterDirector,
    actor: u32,
    goal: Option<u32>,
    pause_until: f64,
    host: &mut dyn Q2MonsterHost,
) {
    if director.get(actor).is_none() {
        return;
    }
    director.set_route(actor, goal, pause_until, host);
    if goal.is_none() || pause_until > host.now() {
        director.set_stand(actor, host);
    } else {
        director.set_walk(actor, host);
    }
    if let Some(target) = goal {
        let yaw = yaw_to(host.origin(actor), host.origin(target));
        if let Some(m) = director.get_mut(actor) {
            m.ideal_yaw = yaw;
        }
    }
}

// ---------------------------------------------------------------------------
// Corner orchestration (`index.ts` `touchPathCorner` /
// `touchCombatPoint`)
// ---------------------------------------------------------------------------

/// Path/combat corner row (`path_corner` / `point_combat`): actor, next
/// `target`, resume `wait`, trumpet `spawnflags`, optional `pathtarget`
/// spawn value and the `targetname` the follower continues to.
#[derive(Clone, Debug, PartialEq)]
pub struct Corner {
    pub actor: u32,
    pub target: String,
    pub wait: f64,
    pub spawnflags: i32,
    pub pathtarget: Option<String>,
    pub targetname: String,
}

/// Corner host seam (`game.pickTarget` / `game.useTargets` / bodies /
/// diagnostics). Defaults are no-ops so tests/small hosts keep
/// compiling; a live host overrides them.
pub trait FollowerHost: Q2MonsterHost {
    /// `game.pickTarget(target)`: picked corner + its `targetname`.
    fn pick_target(&self, _target: &str) -> Option<Corner> {
        let _ = _target;
        None
    }

    /// `game.useTargets(corner, actor)`.
    fn use_targets(&mut self, _corner: &mut Corner, _actor: u32) {
        let _ = (_corner, _actor);
    }

    /// Teleport leg (`spawnflags & 1`, `path_corner`): destination origin
    /// plus the body's bounds min for the floor projection.
    fn corner_destination(&self, _corner: &Corner, _actor: u32) -> Option<([f64; 3], [f64; 3])> {
        let _ = (_corner, _actor);
        None
    }

    /// `path_corner` teleport origin write + `entity-event` 7.
    fn teleport_follower(&mut self, _actor: u32, _origin: [f64; 3]) {
        let _ = (_actor, _origin);
    }

    /// `game.host.diagnostic(message)`.
    fn diagnostic_follow(&mut self, _message: &str) {}

    /// Rerelease flag for the combat `hold` gates; the director owns the
    /// edition, callers pass it through.
    fn rerelease(&self) -> bool {
        self.edition_rerelease()
    }
}

/// Touch outcome for `touch_path_corner` / `touch_combat_point`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FollowerOutcome {
    /// Follower missing or guard rejected the corner.
    Ignored,
    /// Path route advanced.
    PathAdvanced,
    /// Path teleport leg moved the follower first.
    PathTeleported,
    /// Combat route advanced.
    CombatAdvanced,
    /// Combat follower parked on the point.
    Held,
    /// Combat follower left the point.
    Finished,
}

/// Native-or-external path follower (`touchPathCorner`): the director's
/// native follower when it tracks the actor, else the external
/// authored follower.
pub enum PathFollowerRef<'a> {
    Native(NativePathFollower),
    External(ExternalPathFollower<'a>),
}

impl Q2PathFollower for PathFollowerRef<'_> {
    fn actor(&self) -> u32 {
        match self {
            PathFollowerRef::Native(f) => f.actor(),
            PathFollowerRef::External(f) => f.actor(),
        }
    }

    fn move_target(&self, director: &Q2MonsterDirector) -> Option<u32> {
        match self {
            PathFollowerRef::Native(f) => f.move_target(director),
            PathFollowerRef::External(f) => f.move_target(director),
        }
    }

    fn enemy(&self, director: &Q2MonsterDirector) -> Option<u32> {
        match self {
            PathFollowerRef::Native(f) => f.enemy(director),
            PathFollowerRef::External(f) => f.enemy(director),
        }
    }

    fn advance(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        name: &str,
        goal: Option<u32>,
        pause_until: f64,
    ) {
        match self {
            PathFollowerRef::Native(f) => f.advance(director, host, name, goal, pause_until),
            PathFollowerRef::External(f) => f.advance(director, host, name, goal, pause_until),
        }
    }
}

/// Native-or-external combat follower (see [`PathFollowerRef`]).
pub enum CombatFollowerRef<'a> {
    Native(NativeCombatFollower),
    External(ExternalCombatFollower<'a>),
}

impl Q2CombatFollower for CombatFollowerRef<'_> {
    fn move_target(&self, director: &Q2MonsterDirector) -> Option<u32> {
        match self {
            CombatFollowerRef::Native(f) => f.move_target(director),
            CombatFollowerRef::External(f) => f.move_target(director),
        }
    }

    fn enemy(&self, director: &Q2MonsterDirector) -> Option<u32> {
        match self {
            CombatFollowerRef::Native(f) => f.enemy(director),
            CombatFollowerRef::External(f) => f.enemy(director),
        }
    }

    fn old_enemy(&self, director: &Q2MonsterDirector) -> Option<u32> {
        match self {
            CombatFollowerRef::Native(f) => f.old_enemy(director),
            CombatFollowerRef::External(f) => f.old_enemy(director),
        }
    }

    fn activator(&self, director: &Q2MonsterDirector) -> Option<u32> {
        match self {
            CombatFollowerRef::Native(f) => f.activator(director),
            CombatFollowerRef::External(f) => f.activator(director),
        }
    }

    fn walking(&self, director: &Q2MonsterDirector) -> bool {
        match self {
            CombatFollowerRef::Native(f) => f.walking(director),
            CombatFollowerRef::External(f) => f.walking(director),
        }
    }

    fn advance(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        target: &str,
        goal: Option<u32>,
        move_target: Option<u32>,
    ) {
        match self {
            CombatFollowerRef::Native(f) => f.advance(director, host, target, goal, move_target),
            CombatFollowerRef::External(f) => f.advance(director, host, target, goal, move_target),
        }
    }

    fn hold(
        &mut self,
        director: &mut Q2MonsterDirector,
        host: &mut dyn Q2MonsterHost,
        rerelease: bool,
    ) {
        match self {
            CombatFollowerRef::Native(f) => f.hold(director, host, rerelease),
            CombatFollowerRef::External(f) => f.hold(director, host, rerelease),
        }
    }

    fn finish(&mut self, director: &mut Q2MonsterDirector) {
        match self {
            CombatFollowerRef::Native(f) => f.finish(director),
            CombatFollowerRef::External(f) => f.finish(director),
        }
    }
}

/// `path_corner` touch (`index.ts`): only the corner the follower pursues
/// and only while it has no enemy. Handles the `pathtarget` fan-out, the
/// `spawnflags & 1` teleport leg (floor projection + event 7) and the
/// `advance` resume clock (`wait`, else `now + PATH_IDLE` at route end).
pub fn touch_path_corner(
    director: &mut Q2MonsterDirector,
    host: &mut dyn FollowerHost,
    corner: &mut Corner,
    actor: u32,
) -> FollowerOutcome {
    touch_path_corner_with_entry(director, host, corner, actor, None)
}

/// [`touch_path_corner`] with the external authored entry: the native
/// follower when the director tracks the actor, else the authored-entry
/// follower (`context === undefined ? externalPathFollower : native`).
/// The caller refreshes the entry's enemy snapshot from live behavior.
pub fn touch_path_corner_with_entry(
    director: &mut Q2MonsterDirector,
    host: &mut dyn FollowerHost,
    corner: &mut Corner,
    actor: u32,
    entry: Option<&mut AuthoredRouteEntry>,
) -> FollowerOutcome {
    let mut follower: PathFollowerRef<'_> = if director.get(actor).is_some() {
        PathFollowerRef::Native(NativePathFollower { actor })
    } else {
        match entry {
            Some(e) if e.actor == actor => {
                PathFollowerRef::External(ExternalPathFollower { entry: e })
            }
            _ => return FollowerOutcome::Ignored,
        }
    };
    if follower.move_target(director) != Some(corner.actor) || follower.enemy(director).is_some() {
        return FollowerOutcome::Ignored;
    }
    if let Some(path_target) = corner.pathtarget.clone() {
        let saved = corner.target.clone();
        corner.target = path_target;
        host.use_targets(corner, actor);
        corner.target = saved;
    }
    let mut teleported = FollowerOutcome::PathAdvanced;
    let mut next = if corner.target.is_empty() {
        None
    } else {
        host.pick_target(&corner.target)
    };
    if let Some(ref dest) = next {
        if (dest.spawnflags & 1) != 0 {
            let chained_target = dest.target.clone();
            // A teleport corner without a readable follower body aborts
            // the touch (`body === null` return); the host seam reports
            // the destination body, so `None` is that abort.
            let (dest_origin, dest_min) = match host.corner_destination(dest, actor) {
                Some(pair) => pair,
                None => return FollowerOutcome::Ignored,
            };
            // Floor projection: destination floor minus follower
            // feet (`dest.bounds.min.z - body.bounds.min.z`), the
            // host writes the body (native `game.move`, external
            // body write + link) and emits `entity-event` 7.
            let (_, follower_min) = host.bounds(actor);
            let floor = [
                dest_origin[0],
                dest_origin[1],
                dest_origin[2] + dest_min[2] - follower_min[2],
            ];
            host.teleport_follower(actor, floor);
            teleported = FollowerOutcome::PathTeleported;
            next = host.pick_target(&chained_target);
        }
    }
    let pause_until = if corner.wait != 0.0 {
        host.now() + corner.wait
    } else if next.is_none() {
        host.now() + PATH_IDLE
    } else {
        0.0
    };
    let name = next
        .as_ref()
        .map(|c| c.targetname.clone())
        .unwrap_or_default();
    let goal = next.as_ref().map(|c| c.actor);
    follower.advance(director, host, &name, goal, pause_until);
    teleported
}

/// `point_combat` touch (`index.ts`): only the corner the follower
/// pursues (any enemy state). A `target` picks the next corner, a
/// `spawnflags & 1` walker parks (`hold`), a still-current corner
/// finishes, and `pathtarget` fans out to the first player among
/// enemy/oldEnemy/activator (else the follower itself).
pub fn touch_combat_point(
    director: &mut Q2MonsterDirector,
    host: &mut dyn FollowerHost,
    corner: &mut Corner,
    actor: u32,
) -> FollowerOutcome {
    touch_combat_point_with_entry(director, host, corner, actor, None)
}

/// [`touch_combat_point`] with the external authored entry: the native
/// follower when the director tracks the actor, else the authored-entry
/// follower (`context === undefined ? externalCombatFollower : native`).
/// The caller refreshes the entry's enemy/old-enemy/activator snapshots
/// from live behavior and activation state.
pub fn touch_combat_point_with_entry(
    director: &mut Q2MonsterDirector,
    host: &mut dyn FollowerHost,
    corner: &mut Corner,
    actor: u32,
    entry: Option<&mut AuthoredRouteEntry>,
) -> FollowerOutcome {
    let mut follower: CombatFollowerRef<'_> = match director.get(actor) {
        Some(m) => CombatFollowerRef::Native(NativeCombatFollower::new(
            actor,
            m.locomotion == crate::q2_monster_director::Locomotion::Walk,
        )),
        None => match entry {
            Some(e) if e.actor == actor => {
                CombatFollowerRef::External(ExternalCombatFollower { entry: e })
            }
            _ => return FollowerOutcome::Ignored,
        },
    };
    if follower.move_target(director) != Some(corner.actor) {
        return FollowerOutcome::Ignored;
    }
    let rerelease = host.rerelease();
    let mut outcome = FollowerOutcome::CombatAdvanced;
    if !corner.target.is_empty() {
        let picked = host.pick_target(&corner.target);
        let picked_actor = picked.as_ref().map(|c| c.actor);
        follower.advance(
            director,
            host,
            &corner.target.clone(),
            picked_actor,
            picked_actor.or(Some(corner.actor)),
        );
        if picked.is_none() {
            host.diagnostic_follow(&format!(
                "point_combat target {} does not exist",
                corner.target
            ));
        }
        corner.target = String::new();
    } else if (corner.spawnflags & 1) != 0 && follower.walking(director) {
        follower.hold(director, host, rerelease);
        outcome = FollowerOutcome::Held;
    }
    if follower.move_target(director) == Some(corner.actor) {
        follower.finish(director);
        if outcome != FollowerOutcome::Held {
            outcome = FollowerOutcome::Finished;
        }
    }
    if let Some(path_target) = corner.pathtarget.clone() {
        let saved = corner.target.clone();
        corner.target = path_target;
        let activator = [
            follower.enemy(director),
            follower.old_enemy(director),
            follower.activator(director),
        ]
        .into_iter()
        .flatten()
        .find(|candidate| host.is_player(*candidate))
        .unwrap_or(actor);
        host.use_targets(corner, activator);
        corner.target = saved;
    }
    outcome
}

/// Path-corner idle sentinel (`index.ts` `now + 100000000`).
pub const PATH_IDLE: f64 = 100000000.0;

// ---------------------------------------------------------------------------
// runAi orchestration (`ai.ts` `runAi`) over `Q2MonsterDirector`
// ---------------------------------------------------------------------------

/// Shared frame-AI dispatch kinds (`MonsterFrame.ai`, string forms).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAiKind {
    None_ = 0,
    Turn,
    Move,
    SoldierMove,
    Charge,
    Stand,
    Walk,
    Run,
}

/// Parses the `runAi` AI dispatch name; `None` for source AI handlers
/// (dispatched via `definition.ai[name]` by the frame runner).
pub fn run_ai_kind(ai: &str) -> Option<RunAiKind> {
    match ai {
        "stand" => Some(RunAiKind::Stand),
        "walk" => Some(RunAiKind::Walk),
        "run" => Some(RunAiKind::Run),
        "charge" => Some(RunAiKind::Charge),
        "move" => Some(RunAiKind::Move),
        "soldier_move" => Some(RunAiKind::SoldierMove),
        "turn" => Some(RunAiKind::Turn),
        "none" => Some(RunAiKind::None_),
        _ => None,
    }
}

/// `moveFrame` per-frame distance: `holdFrame ? 0 : distance * scale *
/// (rerelease ? frameSeconds * 10 : 1)`.
pub fn move_frame_distance(
    frame_distance: f64,
    scale: f64,
    hold: bool,
    rerelease: bool,
    frame_seconds: f64,
) -> f64 {
    if hold {
        0.0
    } else {
        frame_distance * scale * if rerelease { frame_seconds * 10.0 } else { 1.0 }
    }
}

/// Yaw from one origin to another (`vectorToAnglesRule(..., "native-ai").y`).
pub fn yaw_to(from: [f64; 3], to: [f64; 3]) -> f64 {
    let d = [to[0] - from[0], to[1] - from[1], to[2] - from[2]];
    d[1].atan2(d[0]).to_degrees()
}

/// Enemy eye height check (`ai.ts` `visible`): eye-to-eye trace with
/// `MASK_OPAQUE`; the actor hit passes only in rerelease/rogue. Cloak
/// alpha has no host seam, so a cloaked live target reads visible here.
pub fn visible(
    actor: u32,
    enemy: u32,
    rerelease: bool,
    rogue: bool,
    host: &dyn Q2MonsterHost,
) -> bool {
    let origin = host.origin(actor);
    let target_origin = host.origin(enemy);
    let start = [origin[0], origin[1], origin[2] + host.view_height(actor)];
    let end = [
        target_origin[0],
        target_origin[1],
        target_origin[2] + host.view_height(enemy),
    ];
    let trace = host.trace_visible(start, end, actor, 1 | 8 | 16);
    if trace.fraction >= 1.0 {
        return true;
    }
    (rerelease || rogue) && trace.hit_actor == Some(enemy)
}

/// Target distance (`ai.ts` `targetDistance`): classic is the 3D origin
/// length; rerelease is the axis-separated box gap.
pub fn target_distance(actor: u32, enemy: u32, rerelease: bool, host: &dyn Q2MonsterHost) -> f64 {
    let a = host.origin(actor);
    let b = host.origin(enemy);
    if !rerelease {
        let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        return (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    }
    let (amin, amax) = host.bounds(actor);
    let (bmin, bmax) = host.bounds(enemy);
    let axis = |pa: f64, pa_min: f64, pa_max: f64, pb: f64, pb_min: f64, pb_max: f64| {
        (pb + pb_min - pa - pa_max)
            .max(pa + pa_min - pb - pb_max)
            .max(0.0)
    };
    let dx = axis(a[0], amin[0], amax[0], b[0], bmin[0], bmax[0]);
    let dy = axis(a[1], amin[1], amax[1], b[1], bmin[1], bmax[1]);
    let dz = axis(a[2], amin[2], amax[2], b[2], bmin[2], bmax[2]);
    (dx * dx + dy * dy + dz * dz).sqrt()
}

/// One `runAi` outcome: the attack state `checkAttack` selected and any
/// `findTarget` acquisition the frame consumed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RunAiOutcome {
    pub attacked: Option<AttackState>,
    pub found: Option<u32>,
}

/// `runAi(context, ai, distance)` over the director (`ai.ts`): the
/// none/turn/move/soldier_move/charge/stand/walk dispatch plus the
/// run/combatPoint/soundTarget/chase combat tail. `rerelease` is the
/// director edition (the director owns it; callers pass it through).
///
/// Pure yaw turns set `ideal_yaw` (the host steps the body, the
/// director's `step()` owns the angle commit); movement commits go
/// through the director's public step/pursuit primitives. `found` /
/// `attacked` report the `findTarget` / `checkAttack` results the TS
/// body returns early on.
pub fn run_ai_over_director(
    director: &mut Q2MonsterDirector,
    actor: u32,
    ai: &str,
    distance: f64,
    rerelease: bool,
    host: &mut dyn Q2MonsterHost,
) -> RunAiOutcome {
    let kind = match run_ai_kind(ai) {
        None => return RunAiOutcome::default(),
        Some(k) => k,
    };
    let rogue = director
        .get(actor)
        .map(|m| is_live_ai(&m.classname))
        .unwrap_or(false);
    let extended = rerelease || rogue;
    let (
        alternate_fly,
        manual_steering,
        charging,
        attack_state,
        lefty,
        sidestep_scale,
        enemy,
        stand_ground,
        locomotion,
    ) = match director.get(actor) {
        Some(m) => (
            m.alternate_fly,
            m.manual_steering,
            m.charging,
            m.attack_state,
            m.lefty,
            m.sidestep_scale,
            m.enemy,
            m.stand_ground,
            m.locomotion,
        ),
        None => return RunAiOutcome::default(),
    };

    match kind {
        RunAiKind::None_ => RunAiOutcome::default(),
        RunAiKind::Turn => {
            if distance != 0.0 || alternate_fly {
                let yaw = host.body_yaw(actor);
                director.step_direction(actor, yaw, host);
            }
            if !host.is_live(actor) {
                return RunAiOutcome::default();
            }
            if let Some(found) = director.find_target(actor, host) {
                return RunAiOutcome {
                    found: Some(found),
                    attacked: None,
                };
            }
            if !rerelease || !manual_steering {
                let ideal = director.get(actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
                let current = host.body_yaw(actor);
                director.step_direction(actor, ideal, host);
                let _ = (current, change_yaw_target);
            }
            RunAiOutcome::default()
        }
        RunAiKind::Move | RunAiKind::SoldierMove => {
            if distance != 0.0 {
                let yaw = host.body_yaw(actor);
                director.step_direction(actor, yaw, host);
            }
            if !host.is_live(actor) {
                return RunAiOutcome::default();
            }
            if kind == RunAiKind::SoldierMove && !director.prone_shot(actor, host) {
                director.set_move(actor, "soldier_move_trip");
            }
            RunAiOutcome::default()
        }
        RunAiKind::Charge => {
            run_charge(director, actor, distance, rerelease, rogue, extended, host)
        }
        RunAiKind::Stand => run_stand(director, actor, distance, rerelease, rogue, host),
        RunAiKind::Walk => {
            // `moveToGoal`; `findTarget`; `hasSearch` search stamp (the
            // `search()` move dispatch is the frame's own; `hasSearch`
            // has no director field, so the infantry/soldier kind stands
            // in as it does in the director's walk branch).
            director.move_to_goal(actor, distance, host);
            if !host.is_live(actor) {
                return RunAiOutcome::default();
            }
            if let Some(found) = director.find_target(actor, host) {
                return RunAiOutcome {
                    found: Some(found),
                    attacked: None,
                };
            }
            let now = host.now();
            let has_search = director
                .get(actor)
                .map(|m| m.kind == "infantry" || m.kind == "soldier")
                .unwrap_or(false);
            let idle_time = director.get(actor).map(|m| m.idle_time).unwrap_or(0.0);
            if has_search && now > idle_time {
                let rand = host.random();
                if let Some(m) = director.get_mut(actor) {
                    m.idle_time = if idle_time != 0.0 {
                        now + 15.0 + rand * 15.0
                    } else {
                        now + rand * 15.0
                    };
                }
            }
            let _ = (
                alternate_fly,
                manual_steering,
                charging,
                attack_state,
                lefty,
                sidestep_scale,
                enemy,
                stand_ground,
                locomotion,
            );
            RunAiOutcome::default()
        }
        RunAiKind::Run => {
            run_combat_tail(director, actor, distance, rerelease, rogue, extended, host)
        }
    }
}

/// `runAi("charge")` branch (`ai.ts`): extended tracking, blind lead,
/// charging pursuit, sliding sidestep (tesla side 0, `lefty` reserve),
/// straight step, then the rerelease 50-range turn-in.
fn run_charge(
    director: &mut Q2MonsterDirector,
    actor: u32,
    distance: f64,
    rerelease: bool,
    rogue: bool,
    extended: bool,
    host: &mut dyn Q2MonsterHost,
) -> RunAiOutcome {
    let enemy = director.get(actor).and_then(|m| m.enemy);
    if extended && enemy.is_none() {
        return RunAiOutcome::default();
    }
    if let Some(e) = enemy {
        if rogue && !rerelease && visible(actor, e, rerelease, rogue, host) {
            if let Some(m) = director.get_mut(actor) {
                m.blind_target = host.origin(e);
            }
        }
        // `faceEnemy` / `changeYaw`: face the enemy, or under manual
        // steering face the blind-fire target (zero blind target falls
        // back to the enemy, as the director's `face_blind` does); the
        // host commits the turn toward `ideal_yaw`.
        let manual = director
            .get(actor)
            .map(|m| m.manual_steering)
            .unwrap_or(false);
        if !manual {
            let yaw = yaw_to(host.origin(actor), host.origin(e));
            if let Some(m) = director.get_mut(actor) {
                m.ideal_yaw = yaw;
            }
        } else {
            let blind = director
                .get(actor)
                .map(|m| m.blind_target)
                .unwrap_or([0.0, 0.0, 0.0]);
            let yaw = if blind == [0.0, 0.0, 0.0] {
                yaw_to(host.origin(actor), host.origin(e))
            } else {
                yaw_to(host.origin(actor), blind)
            };
            if let Some(m) = director.get_mut(actor) {
                m.ideal_yaw = yaw;
            }
        }
        if rerelease && visible(actor, e, rerelease, rogue, host) {
            let vel = host.velocity(e);
            let lead = [
                host.origin(e)[0] - vel[0] * 0.1,
                host.origin(e)[1] - vel[1] * 0.1,
                host.origin(e)[2] - vel[2] * 0.1,
            ];
            if let Some(m) = director.get_mut(actor) {
                m.blind_target = lead;
            }
        }
        let alt = director
            .get(actor)
            .map(|m| m.alternate_fly)
            .unwrap_or(false);
        if distance != 0.0 || alt {
            let charging = director.get(actor).map(|m| m.charging).unwrap_or(false);
            if extended && charging {
                director.move_to_goal(actor, distance, host);
                return RunAiOutcome::default();
            }
            let attack_state = director
                .get(actor)
                .map(|m| m.attack_state)
                .unwrap_or(AttackState::Straight);
            if extended && attack_state == AttackState::Sliding {
                let enemy_class = host.classname(e);
                let lefty = director.get(actor).map(|m| m.lefty).unwrap_or(false);
                let side = charge_slide_side(&enemy_class, rogue && !rerelease, rerelease, lefty);
                let scale = director.get(actor).map(|m| m.sidestep_scale).unwrap_or(0.0);
                let _sideways = charge_sidestep_distance(distance, rerelease, scale);
                let ideal = director.get(actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
                if host.slide_blocked(actor) {
                    director.slide_failed(actor, host);
                    director.step_direction(actor, ideal - side, host);
                } else {
                    director.step_direction(actor, ideal + side, host);
                }
            } else {
                let yaw = director.get(actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
                director.step_direction(actor, yaw, host);
            }
        }
        if rerelease && target_distance(actor, e, rerelease, host) <= 50.0 {
            let ideal = director.get(actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
            director.step_direction(actor, ideal, host);
        }
        if !host.is_live(actor) {
            return RunAiOutcome::default();
        }
    }
    // Classic charge without an enemy still walks the frame distance
    // along the body heading (extended editions returned above).
    if enemy.is_none() {
        let alt = director
            .get(actor)
            .map(|m| m.alternate_fly)
            .unwrap_or(false);
        if distance != 0.0 || alt {
            let yaw = host.body_yaw(actor);
            director.step_direction(actor, yaw, host);
        }
    }
    RunAiOutcome::default()
}

/// `runAi("stand")` branch (`ai.ts`): on `standGround` it faces and
/// attacks the enemy (rerelease hold overlap re-enters pursuit);
/// otherwise the rerelease enemy run and the paused walk/idle path.
fn run_stand(
    director: &mut Q2MonsterDirector,
    actor: u32,
    distance: f64,
    rerelease: bool,
    rogue: bool,
    host: &mut dyn Q2MonsterHost,
) -> RunAiOutcome {
    // Frame-distance walk along the body heading before any decision.
    let alternate_fly = director
        .get(actor)
        .map(|m| m.alternate_fly)
        .unwrap_or(false);
    if distance != 0.0 || alternate_fly {
        let yaw = host.body_yaw(actor);
        director.step_direction(actor, yaw, host);
    }
    if !host.is_live(actor) {
        return RunAiOutcome::default();
    }
    let now = host.now();
    let (stand_ground, enemy, has_sound, reached_hold, move_target) = match director.get(actor) {
        Some(m) => (
            m.stand_ground,
            m.enemy,
            m.sound_owner.is_some(),
            m.reached_hold,
            m.move_target,
        ),
        None => return RunAiOutcome::default(),
    };
    if stand_ground {
        if rerelease && reached_hold {
            if let Some(goal) = move_target {
                let overlaps = box_overlaps(
                    host.origin(actor),
                    host.bounds(actor),
                    host.origin(goal),
                    host.bounds(goal),
                );
                if !overlaps {
                    if let Some(m) = director.get_mut(actor) {
                        m.stand_ground = false;
                        m.reached_hold = false;
                        m.third_eye = false;
                        m.combat_point = true;
                    }
                    director.set_run(actor, host);
                    return RunAiOutcome::default();
                }
            }
        }
        if let Some(e) = enemy {
            let noise = host.classname(e) == "player_noise";
            if !(rerelease && noise) {
                let yaw = yaw_to(host.origin(actor), host.origin(e));
                if let Some(m) = director.get_mut(actor) {
                    m.ideal_yaw = yaw;
                }
                // `temporaryStandGround` release has no director field
                // yet (remainder); `changeYaw` toward the faced yaw is
                // the ordering step, skipped for rogue manual steering.
                let manual = director
                    .get(actor)
                    .map(|m| m.manual_steering)
                    .unwrap_or(false);
                if !rogue || !manual {
                    director.step_direction(actor, yaw, host);
                }
                let dist = target_distance(actor, e, rerelease, host);
                let attacked = director.check_attack(actor, dist, host);
                let attacking = attacked != AttackState::Straight;
                if rogue {
                    if visible(actor, e, rerelease, rogue, host) {
                        let origin = host.origin(e);
                        if let Some(m) = director.get_mut(actor) {
                            m.lost_sight = false;
                            m.last_sighting = origin;
                            m.blind_target = origin;
                            m.trail_time = now;
                            m.blind_delay = 0.0;
                        }
                    } else if !attacking {
                        if let Some(found) = director.find_target(actor, host) {
                            return RunAiOutcome {
                                found: Some(found),
                                attacked: None,
                            };
                        }
                    }
                }
                if attacking {
                    let state = director.get(actor).map(|m| m.attack_state);
                    return RunAiOutcome {
                        attacked: state.filter(|s| *s != AttackState::Straight),
                        found: None,
                    };
                }
                return RunAiOutcome::default();
            }
        }
        if let Some(found) = director.find_target(actor, host) {
            return RunAiOutcome {
                found: Some(found),
                attacked: None,
            };
        }
        return RunAiOutcome::default();
    }
    if rerelease && !has_sound {
        if let Some(e) = enemy {
            // `entity.goal = entity.enemy` (director conflates goal/moveTarget).
            if let Some(m) = director.get_mut(actor) {
                m.move_target = Some(e);
            }
            director.set_run(actor, host);
            let yaw = yaw_to(host.origin(actor), host.origin(e));
            if let Some(m) = director.get_mut(actor) {
                m.ideal_yaw = yaw;
            }
            return RunAiOutcome::default();
        }
    }
    if let Some(found) = director.find_target(actor, host) {
        return RunAiOutcome {
            found: Some(found),
            attacked: None,
        };
    }
    let pause = director.get(actor).map(|m| m.pause_time).unwrap_or(0.0);
    if now > pause {
        director.set_walk(actor, host);
        return RunAiOutcome::default();
    }
    // `hasIdle` fidget clock, suppressed for ambush (`spawnflags & 1`)
    // monsters; the fidget move dispatch is the frame's own (`hasIdle`
    // has no director field, so the infantry/soldier kind stands in as
    // it does for `hasSearch` in the walk branch).
    let (has_idle, spawnflags, idle_time) = match director.get(actor) {
        Some(m) => (
            m.kind == "infantry" || m.kind == "soldier",
            m.spawnflags,
            m.idle_time,
        ),
        None => (false, 0, 0.0),
    };
    if has_idle && (spawnflags & 1) == 0 && now > idle_time {
        let rand = host.random();
        if let Some(m) = director.get_mut(actor) {
            m.idle_time = if idle_time != 0.0 {
                now + 15.0 + rand * 15.0
            } else {
                now + rand * 15.0
            };
        }
    }
    RunAiOutcome::default()
}

/// `runAi` combat tail (run/combatPoint/soundTarget/chase) (`ai.ts`):
/// combat-point pursuit first, then rogue duck reset, hint path, sound
/// arrival/pursuit, checkAttack, sliding, charging face, attacking
/// advance, standGround stop, rerelease 50-range turn, lost-hint check,
/// coop re-acquire, moveToGoal pursuit, search expiry.
fn run_combat_tail(
    director: &mut Q2MonsterDirector,
    actor: u32,
    distance: f64,
    rerelease: bool,
    rogue: bool,
    extended: bool,
    host: &mut dyn Q2MonsterHost,
) -> RunAiOutcome {
    // `state.combatPoint` pursuit precedes the chase tail. Rerelease may
    // still attack from the route; a held point left behind (no goal,
    // 160+ away, or solid-blocked) releases back to enemy pursuit
    // (`entity.goal = entity.enemy`, director-conflated to moveTarget).
    if director.get(actor).map(|m| m.combat_point).unwrap_or(false) {
        if rerelease {
            let enemy = director.get(actor).and_then(|m| m.enemy);
            let dist = match enemy {
                Some(e) => target_distance(actor, e, rerelease, host),
                None => f64::INFINITY,
            };
            let attacked = director.check_attack(actor, dist, host);
            if attacked != AttackState::Straight {
                let state = director.get(actor).map(|m| m.attack_state);
                return RunAiOutcome {
                    attacked: state.filter(|s| *s != AttackState::Straight),
                    found: None,
                };
            }
            if director.get(actor).map(|m| m.reached_hold).unwrap_or(false) {
                let self_origin = host.origin(actor);
                let away = match director.get(actor).and_then(|m| m.move_target) {
                    None => true,
                    Some(goal) => {
                        let point = host.origin(goal);
                        let d = [
                            point[0] - self_origin[0],
                            point[1] - self_origin[1],
                            point[2] - self_origin[2],
                        ];
                        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() > 160.0
                            || host
                                .trace_visible(
                                    self_origin,
                                    point,
                                    actor,
                                    monster_solid_mask(rerelease),
                                )
                                .fraction
                                < 1.0
                    }
                };
                if away {
                    if let Some(m) = director.get_mut(actor) {
                        m.reached_hold = false;
                        m.third_eye = false;
                        m.combat_point = false;
                        m.move_target = m.enemy;
                    }
                    return RunAiOutcome::default();
                }
            }
        }
        director.move_to_goal(actor, distance, host);
        return RunAiOutcome::default();
    }
    let now = host.now();
    if rogue && !rerelease {
        director.set_duck(actor, false);
        let needs_restore = director
            .get(actor)
            .map(|m| host.bounds(actor).1[2] != m.normal_height)
            .unwrap_or(false);
        if needs_restore {
            if let Some(m) = director.get_mut(actor) {
                m.next_duck_time = now + 0.5;
            }
            host.set_can_damage(actor, true);
        }
    }
    if director.get(actor).map(|m| m.hint_path).unwrap_or(false)
        && host.run_hint_path(actor, distance)
    {
        return RunAiOutcome::default();
    }
    let mut already_moved = false;
    let mut sound_found: Option<u32> = None;
    if director.get(actor).and_then(|m| m.sound_owner).is_some() {
        // Sound pursuit (`ai.ts`): freshness gates only `checkAttack`
        // (perception-side), never this pursuit. Arrival parks the
        // monster (temporary stand ground has no director field yet);
        // otherwise pursue the noise and fall through only when
        // `findTarget` acquires.
        let sound_origin = director
            .get(actor)
            .map(|m| m.sound_origin)
            .unwrap_or([0.0, 0.0, 0.0]);
        let sound_owner = director
            .get(actor)
            .and_then(|m| m.sound_owner)
            .expect("checked");
        let noise = host.origin(sound_owner);
        let arrived = if rerelease {
            let (smin, smax) = host.bounds(actor);
            let (nmin, nmax) = host.bounds(sound_owner);
            let cur = host.origin(actor);
            facing_ideal(
                host.body_yaw(actor),
                director.get(actor).map(|m| m.ideal_yaw).unwrap_or(0.0),
            ) && (0..3).all(|i| {
                noise[i] + nmin[i] <= cur[i] + smax[i] + distance
                    && noise[i] + nmax[i] >= cur[i] + smin[i] - distance
            })
        } else {
            let cur = host.origin(actor);
            let d = [
                cur[0] - sound_origin[0],
                cur[1] - sound_origin[1],
                cur[2] - sound_origin[2],
            ];
            (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt() < 64.0
        };
        if arrived {
            if let Some(m) = director.get_mut(actor) {
                m.stand_ground = true;
            }
            director.set_stand(actor, host);
            return RunAiOutcome::default();
        }
        director.move_to_goal(actor, distance, host);
        already_moved = extended;
        if !host.is_live(actor) {
            return RunAiOutcome::default();
        }
        match director.find_target(actor, host) {
            Some(found) => sound_found = Some(found),
            None => return RunAiOutcome::default(),
        }
    }
    let enemy = director.get(actor).and_then(|m| m.enemy);
    if enemy.is_none() {
        if let Some(found) = director.find_target(actor, host) {
            return RunAiOutcome {
                found: Some(found),
                attacked: None,
            };
        }
        let pause = director.get(actor).map(|m| m.pause_time).unwrap_or(0.0);
        if now > pause {
            director.set_walk(actor, host);
        }
        return RunAiOutcome::default();
    }
    let e = enemy.expect("checked");
    // The rerelease combat-point 100-range gate lives in `checkAttack`
    // (`perception.ts`), not here; combat-point pursuit returned above.
    let dist = target_distance(actor, e, rerelease, host);
    let attacked = director.check_attack(actor, dist, host);
    let visible_now = visible(actor, e, rerelease, rogue, host);
    if extended {
        if !visible_now
            && director
                .get(actor)
                .map(|m| m.attack_state)
                .unwrap_or(AttackState::Straight)
                == AttackState::Sliding
        {
            if let Some(m) = director.get_mut(actor) {
                m.attack_state = AttackState::Straight;
            }
        }
        if director.get(actor).map(|m| m.dodging).unwrap_or(false) {
            if let Some(m) = director.get_mut(actor) {
                m.attack_state = AttackState::Sliding;
            }
        }
    }
    let fired = attacked != AttackState::Straight;
    if !extended && fired {
        let state = director.get(actor).map(|m| m.attack_state);
        return RunAiOutcome {
            attacked: state.filter(|s| *s != AttackState::Straight),
            found: sound_found,
        };
    }
    if director
        .get(actor)
        .map(|m| m.attack_state)
        .unwrap_or(AttackState::Straight)
        == AttackState::Sliding
    {
        if !already_moved {
            director.slide(actor, distance, host);
        }
        // A slide that settled to straight (`finishDodge`) falls through.
        let still_sliding = director
            .get(actor)
            .map(|m| m.attack_state)
            .unwrap_or(AttackState::Straight)
            == AttackState::Sliding;
        if !fired && still_sliding {
            return RunAiOutcome {
                attacked: None,
                found: sound_found,
            };
        }
    } else if director.get(actor).map(|m| m.charging).unwrap_or(false)
        && !director
            .get(actor)
            .map(|m| m.manual_steering)
            .unwrap_or(false)
    {
        let yaw = yaw_to(host.origin(actor), host.origin(e));
        if let Some(m) = director.get_mut(actor) {
            m.ideal_yaw = yaw;
        }
    }
    if fired {
        // An attacking straight monster still closes the frame distance.
        let (attack_state, stand_ground_now, alternate_fly) = match director.get(actor) {
            Some(m) => (m.attack_state, m.stand_ground, m.alternate_fly),
            None => (AttackState::Straight, false, false),
        };
        if (distance != 0.0 || alternate_fly)
            && !already_moved
            && attack_state == AttackState::Straight
            && !stand_ground_now
        {
            director.move_to_goal(actor, distance, host);
        }
        let state = director.get(actor).map(|m| m.attack_state);
        return RunAiOutcome {
            attacked: state.filter(|s| *s != AttackState::Straight),
            found: sound_found,
        };
    }
    if director.get(actor).map(|m| m.stand_ground).unwrap_or(false) {
        return RunAiOutcome {
            attacked: None,
            found: sound_found,
        };
    }
    if rerelease && dist <= 50.0 {
        let ideal = director.get(actor).map(|m| m.ideal_yaw).unwrap_or(0.0);
        director.step_direction(actor, ideal, host);
    }
    if !visible_now {
        if host.check_lost_hint_path(actor) {
            return RunAiOutcome::default();
        }
        if host.coop_mode() {
            if let Some(found) = director.find_target(actor, host) {
                return RunAiOutcome {
                    found: Some(found),
                    attacked: None,
                };
            }
        }
    } else {
        let origin = host.origin(e);
        if let Some(m) = director.get_mut(actor) {
            m.search_time = now + 5.0;
            m.last_sighting = origin;
        }
    }
    if !already_moved {
        director.move_to_goal(actor, distance, host);
    }
    if !host.is_live(actor) {
        return RunAiOutcome::default();
    }
    let search_time = director.get(actor).map(|m| m.search_time).unwrap_or(0.0);
    if search_time != 0.0 && now > search_time + 20.0 {
        if let Some(m) = director.get_mut(actor) {
            m.search_time = 0.0;
        }
    }
    RunAiOutcome {
        attacked: None,
        found: sound_found,
    }
}

/// Axis overlap test for the rerelease hold-combat re-entry check
/// (`ai.ts` `stand` branch).
fn box_overlaps(
    a: [f64; 3],
    a_bounds: ([f64; 3], [f64; 3]),
    b: [f64; 3],
    b_bounds: ([f64; 3], [f64; 3]),
) -> bool {
    (0..3).all(|i| {
        b[i] + b_bounds.0[i] <= a[i] + a_bounds.1[i] && b[i] + b_bounds.1[i] >= a[i] + a_bounds.0[i]
    })
}

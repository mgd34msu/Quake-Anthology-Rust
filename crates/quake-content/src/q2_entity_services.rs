// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 entity-services kernels. Pure core of
//! `src/content/q2/foundation/entity-services.ts` (host wiring stays
//! out; allocation, spawnflag masking, targeting, and damage helpers
//! are exact).

/// Solid trace mask for canDamage.
pub const MASK_SOLID: i32 = 3;
/// Source slot of worldspawn.
pub const WORLDSPAWN_SLOT: i32 = 0;
/// Freed slot reuse: recently freed (<2s) slots are not reused.
pub const FREED_REUSE_AGE: f64 = 0.5;
/// Freed slot immediate-reuse floor: below 2s counts as fresh.
pub const FREED_FRESH: f64 = 2.0;
/// pickTarget stores at most eight matches.
pub const PICK_TARGET_CAP: usize = 8;
/// canDamage corner offsets.
pub const CAN_DAMAGE_CORNERS: [(f64, f64, f64); 4] = [
    (15.0, 15.0, 0.0),
    (15.0, -15.0, 0.0),
    (-15.0, 15.0, 0.0),
    (-15.0, -15.0, 0.0),
];

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Spawnflags mask: rerelease clears 0xff00, classic clears 0x1f00.
pub fn spawnflags_mask(rerelease: bool) -> i32 {
    if rerelease {
        !0xff00
    } else {
        !0x1f00
    }
}

/// Apply the spawnflags mask.
pub fn masked_spawnflags(spawnflags: i32, rerelease: bool) -> i32 {
    spawnflags & spawnflags_mask(rerelease)
}

/// Freed-slot reuse eligibility.
pub fn freed_reusable(freed: f64, now: f64) -> bool {
    freed < FREED_FRESH || now - freed > FREED_REUSE_AGE
}

/// Smallest reusable freed slot, if any.
pub fn reusable_slot(freed: &[i32], freed_times: &[f64], now: f64) -> Option<i32> {
    let mut reusable: Option<i32> = None;
    for (candidate, freed_time) in freed.iter().zip(freed_times.iter()) {
        if freed_reusable(*freed_time, now) && reusable.is_none_or(|best| *candidate < best) {
            reusable = Some(*candidate);
        }
    }
    reusable
}

/// Allocated slot: worldspawn is slot 0, else the reusable slot or the
/// next source slot (post-increment).
pub fn allocated_slot(classname: &str, reusable: Option<i32>, next_source: &mut i32) -> i32 {
    if classname == "worldspawn" {
        WORLDSPAWN_SLOT
    } else if let Some(slot) = reusable {
        slot
    } else {
        let slot = *next_source;
        *next_source += 1;
        slot
    }
}

/// pickTarget index into the first-8 matches.
pub fn pick_target_index(count: usize, random: f64) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let clamped = count.min(PICK_TARGET_CAP);
    let index = (random * clamped as f64).floor() as usize;
    if index < clamped {
        Some(index)
    } else {
        Some(clamped - 1)
    }
}

/// Sound for the use-targets message.
pub fn noise_index(classname: &str, sounds: i32, noise: Option<&str>) -> &'static str {
    match classname {
        "target_secret" | "target_goal" => {
            // noise override handled by caller via noise string
            let _ = noise;
            "misc/secret.wav"
        }
        "trigger_once" | "trigger_multiple" => match sounds {
            1 => "misc/secret.wav",
            2 => "misc/talk.wav",
            3 => "misc/trigger1.wav",
            _ => "misc/talk1.wav",
        },
        _ => "misc/talk1.wav",
    }
}

/// areaportal skip: door entities never activate areaportals.
pub fn areaportal_skip(target_classname: &str, source_classname: &str) -> bool {
    target_classname == "func_areaportal"
        && (source_classname == "func_door" || source_classname == "func_door_rotating")
}

/// Radius damage points: damage minus half the center distance.
pub fn radius_points(damage: f64, distance: f64, self_damage: bool) -> i32 {
    let mut points = damage - 0.5 * distance;
    if self_damage {
        points *= 0.5;
    }
    (f(points)) as i32
}

/// Radius damage flags gain the damage bit.
pub fn radius_flags(flags: i32) -> i32 {
    flags | 1
}

/// Schedule time: rerelease rounds to milliseconds explicitly.
pub fn schedule_time(now: f64, delay: f64, rerelease: bool) -> f64 {
    if rerelease {
        ((now * 1000.0).round() + (delay * 1000.0).round()) / 1000.0
    } else {
        now + delay
    }
}

/// Attack sequence: post-increment.
pub fn next_sequence(sequence: &mut i32) -> i32 {
    let value = *sequence;
    *sequence += 1;
    value
}

#[cfg(test)]
mod q2_entity_services_tests {
    use super::*;

    #[test]
    fn allocation() {
        assert_eq!(MASK_SOLID, 3);
        assert_eq!(masked_spawnflags(0xffff, true), 0x00ff);
        assert_eq!(masked_spawnflags(0xffff, false), 0xe0ff);
        assert!(freed_reusable(1.0, 5.0));
        assert!(freed_reusable(3.0, 4.0));
        assert!(!freed_reusable(3.0, 3.4));
        assert_eq!(reusable_slot(&[5, 2, 9], &[3.0, 10.0, 1.0], 4.0), Some(5));
        let mut next = 7;
        assert_eq!(allocated_slot("worldspawn", Some(3), &mut next), 0);
        assert_eq!(next, 7);
        assert_eq!(allocated_slot("info_player_start", Some(3), &mut next), 3);
        assert_eq!(allocated_slot("info_player_start", None, &mut next), 7);
        assert_eq!(next, 8);
    }

    #[test]
    fn targeting_and_damage() {
        assert_eq!(pick_target_index(3, 0.5), Some(1));
        assert_eq!(pick_target_index(20, 0.999), Some(7));
        assert_eq!(pick_target_index(0, 0.5), None);
        assert_eq!(noise_index("target_secret", 0, None), "misc/secret.wav");
        assert_eq!(noise_index("trigger_once", 1, None), "misc/secret.wav");
        assert_eq!(noise_index("trigger_multiple", 2, None), "misc/talk.wav");
        assert_eq!(
            noise_index("trigger_multiple", 3, None),
            "misc/trigger1.wav"
        );
        assert_eq!(noise_index("trigger_multiple", 0, None), "misc/talk1.wav");
        assert_eq!(noise_index("func_door", 0, None), "misc/talk1.wav");
        assert!(areaportal_skip("func_areaportal", "func_door"));
        assert!(areaportal_skip("func_areaportal", "func_door_rotating"));
        assert!(!areaportal_skip("func_areaportal", "func_plat"));
        assert_eq!(radius_points(100.0, 40.0, false), 80);
        assert_eq!(radius_points(100.0, 40.0, true), 40);
        assert_eq!(radius_flags(0), 1);
        assert_eq!(radius_flags(4), 5);
        assert_eq!(schedule_time(2.0, 0.1, true), 2.1);
        assert_eq!(schedule_time(2.0, 0.1, false), 2.1);
        let mut seq = 5;
        assert_eq!(next_sequence(&mut seq), 5);
        assert_eq!(next_sequence(&mut seq), 6);
    }
}

/// Member eligibility for `findTeams` under one master: the candidate is
/// not the master, sorts after the master, shares the team name, and is
/// not already a member (`flags & 0x400`).
pub fn team_member_eligible(
    is_self: bool,
    member_slot: i32,
    master_slot: i32,
    team_match: bool,
    already_member: bool,
) -> bool {
    !is_self && member_slot > master_slot && team_match && !already_member
}

/// Rerelease train repair applies to flagged `func_train` masters with
/// spawnflag 8 (`G_FixTeams`).
pub fn train_repair_applies(classname: &str, spawnflags: i32, flagged: bool) -> bool {
    classname == "func_train" && (spawnflags & 8) != 0 && flagged
}

/// Team-master flag for a master: rerelease sets both 0x400 and 0x4000000
/// for train repair detection; classic sets only the master link.
pub fn team_master_flags(rerelease: bool) -> i32 {
    if rerelease {
        0x400 | 0x4000000
    } else {
        0x400
    }
}

/// Fallback worldspawn source slot.
pub const TEAM_WORLDSPAWN_SLOT: i32 = 0;

#[cfg(test)]
mod team_tests {
    use super::*;

    #[test]
    fn member_eligibility() {
        assert!(team_member_eligible(false, 5, 2, true, false));
        assert!(!team_member_eligible(true, 5, 2, true, false));
        assert!(!team_member_eligible(false, 2, 2, true, false));
        assert!(!team_member_eligible(false, 1, 2, true, false));
        assert!(!team_member_eligible(false, 5, 2, false, false));
        assert!(!team_member_eligible(false, 5, 2, true, true));
    }

    #[test]
    fn train_repair() {
        assert!(train_repair_applies("func_train", 8, true));
        assert!(train_repair_applies("func_train", 9, true));
        assert!(!train_repair_applies("func_train", 0, true));
        assert!(!train_repair_applies("func_plat", 8, true));
        assert!(!train_repair_applies("func_train", 8, false));
        assert_eq!(team_master_flags(true), 0x400 | 0x4000000);
        assert_eq!(team_master_flags(false), 0x400);
        assert_eq!(TEAM_WORLDSPAWN_SLOT, 0);
    }
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): use-targets, removal, damage, and
// monster-target kernels from `entity-services.ts`.
// ---------------------------------------------------------------------------

/// `useTargets` delay routing: non-zero delay without ignore schedules a
/// `DelayedUse` thought.
pub fn use_targets_delayed(delay: f64, ignore_delay: bool) -> bool {
    delay != 0.0 && !ignore_delay
}

/// `remove` guard: `bodyque` and player slots (<= maxClients) are never
/// released; everything else is.
pub fn remove_releases(classname: &str, source_slot: Option<i32>, max_clients: i32) -> bool {
    if classname == "bodyque" {
        return false;
    }
    match source_slot {
        Some(slot) if slot <= max_clients => false,
        _ => true,
    }
}

/// `monsterTarget` notarget: flag 32, rerelease also 0x1008000.
pub fn monster_notarget(flags: i32, rerelease: bool) -> bool {
    (flags & 32) != 0 || (rerelease && (flags & 0x1008000) != 0)
}

/// `dodgeables` pruning: live map entry, projectile, dodgeable.
pub fn dodgeable_live(in_map: bool, projectile: bool, dodgeable: bool) -> bool {
    in_map && projectile && dodgeable
}

/// `canDamage` destination: push motion aims at the bounds center.
pub fn can_damage_destination(
    origin: [f64; 3],
    bounds_min: [f64; 3],
    bounds_max: [f64; 3],
    push_motion: bool,
) -> [f64; 3] {
    if push_motion {
        [
            origin[0] + (bounds_min[0] + bounds_max[0]) * 0.5,
            origin[1] + (bounds_min[1] + bounds_max[1]) * 0.5,
            origin[2] + (bounds_min[2] + bounds_max[2]) * 0.5,
        ]
    } else {
        origin
    }
}

/// `canDamage` corner fallback applies only when the target is not a mover.
pub fn can_damage_needs_corners(push_motion: bool) -> bool {
    !push_motion
}

/// `radiusDamage` point filter: points must be positive and canDamage.
pub fn radius_eligible(points: i32, can_damage: bool) -> bool {
    points > 0 && can_damage
}

/// `radiusDamage` flags gain the damage bit.
pub fn radius_flags_with_damage(flags: i32) -> i32 {
    flags | 1
}

/// Delayed-use thought placement origin: the entity origin is kept.
pub fn delayed_use_uses_delay(delay: f64) -> f64 {
    delay
}

/// Disguise violation still targetable while live and unexpired.
pub fn disguise_targetable(disguise_until: Option<f64>, now: f64, live: bool) -> bool {
    match disguise_until {
        Some(until) => live && until > now,
        None => false,
    }
}

#[cfg(test)]
mod q2_entity_services_live_tests {
    use super::*;

    #[test]
    fn use_and_remove() {
        assert!(use_targets_delayed(0.5, false));
        assert!(!use_targets_delayed(0.0, false));
        assert!(!use_targets_delayed(0.5, true));
        assert!(!remove_releases("bodyque", Some(100), 16));
        assert!(!remove_releases("player", Some(1), 16));
        assert!(!remove_releases("player", Some(16), 16));
        assert!(remove_releases("func_door", Some(17), 16));
        assert!(remove_releases("func_door", None, 16));
        assert!(monster_notarget(32, false));
        assert!(!monster_notarget(0, false));
        assert!(monster_notarget(0x1008000, true));
        assert!(!monster_notarget(0x1008000, false));
        assert!(dodgeable_live(true, true, true));
        assert!(!dodgeable_live(true, true, false));
        assert!(!dodgeable_live(false, true, true));
    }

    #[test]
    fn damage_and_disguise() {
        let center = can_damage_destination([0.0, 0.0, 0.0], [-16.0, -16.0, -16.0], [16.0, 16.0, 32.0], true);
        assert_eq!(center, [0.0, 0.0, 8.0]);
        let origin = can_damage_destination([1.0, 2.0, 3.0], [-16.0, -16.0, -16.0], [16.0, 16.0, 32.0], false);
        assert_eq!(origin, [1.0, 2.0, 3.0]);
        assert!(!can_damage_needs_corners(true));
        assert!(can_damage_needs_corners(false));
        assert!(radius_eligible(10, true));
        assert!(!radius_eligible(0, true));
        assert!(!radius_eligible(10, false));
        assert_eq!(radius_flags_with_damage(4), 5);
        assert!(disguise_targetable(Some(2.0), 1.0, true));
        assert!(!disguise_targetable(Some(2.0), 2.0, true));
        assert!(!disguise_targetable(None, 1.0, true));
        assert_eq!(CAN_DAMAGE_CORNERS.len(), 4);
        assert_eq!(MASK_SOLID, 3);
    }
}

// ---------------------------------------------------------------------------
// Live composition (`Q2EntityServices` in
// `src/content/q2/foundation/entity-services.ts`). Host trace/combat/entity
// writes stay as trait seams; all sequencing is live over the kernels above.
// ---------------------------------------------------------------------------

/// Host seam for entity services (trace, bodies, scheduling).
pub trait Q2EntityServicesHost {
    fn now(&self) -> f64;
    fn random(&mut self) -> f64;
    fn trace_fraction(&self, start: [f64; 3], end: [f64; 3], ignore: Option<u32>, mask: i32) -> f64;
    fn trace_hits_target(&self, start: [f64; 3], end: [f64; 3], target: u32, ignore: u32, mask: i32) -> bool {
        let _ = (start, end, target, ignore, mask);
        false
    }
    fn is_live(&self, actor: u32) -> bool;
    fn source_slot(&self, actor: u32) -> Option<i32>;
    fn entity_motion(&self, actor: u32) -> &'static str;
    fn entity_origin(&self, actor: u32) -> Option<[f64; 3]>;
    fn entity_bounds(&self, actor: u32) -> Option<([f64; 3], [f64; 3])>;
    fn max_clients(&self) -> i32 {
        8
    }
    fn rerelease(&self) -> bool {
        false
    }
}

/// Live entity-services state (allocation, sequence, spawnflags).
#[derive(Clone, Debug)]
pub struct Q2EntityServicesLive {
    pub next_source_slot: i32,
    pub sequence: i32,
    pub freed_slots: Vec<(i32, f64)>,
    pub max_clients: i32,
    pub rerelease: bool,
}

impl Q2EntityServicesLive {
    pub fn new(max_clients: i32, rerelease: bool) -> Self {
        Self {
            next_source_slot: max_clients + 1,
            sequence: 0,
            freed_slots: Vec::new(),
            max_clients,
            rerelease,
        }
    }

    /// `allocateActor`: worldspawn slot 0, else smallest reusable or next.
    pub fn allocate(&mut self, classname: &str, now: f64) -> i32 {
        let freed: Vec<i32> = self.freed_slots.iter().map(|(s, _)| *s).collect();
        let times: Vec<f64> = self.freed_slots.iter().map(|(_, t)| *t).collect();
        let reusable = reusable_slot(&freed, &times, now);
        let slot = if classname == "worldspawn" {
            WORLDSPAWN_SLOT
        } else if let Some(r) = reusable {
            r
        } else {
            let slot = self.next_source_slot;
            self.next_source_slot += 1;
            slot
        };
        self.freed_slots.retain(|(s, _)| *s != slot);
        slot
    }

    /// `attach` spawnflags masking.
    pub fn masked_spawnflags(&self, raw: i32) -> i32 {
        masked_spawnflags(raw, self.rerelease)
    }

    /// Release a slot (host calls on actor release; `<= maxClients` and
    /// `bodyque` are never released, see `remove_releases`).
    pub fn note_free(&mut self, classname: &str, source_slot: Option<i32>, now: f64) {
        if !remove_releases(classname, source_slot, self.max_clients) {
            return;
        }
        if let Some(slot) = source_slot {
            if slot > self.max_clients {
                self.freed_slots.push((slot, now));
            }
        }
    }

    /// `pickTarget` index over the first-8 matches.
    pub fn pick_target(&self, count: usize, random: f64) -> Option<usize> {
        pick_target_index(count, random)
    }

    /// `attack` sequence post-increment.
    pub fn attack_sequence(&mut self) -> i32 {
        let value = self.sequence;
        self.sequence += 1;
        value
    }

    /// `schedule` time (rerelease millisecond rounding).
    pub fn schedule_time(&self, now: f64, delay: f64) -> f64 {
        crate::q2_entity_services::schedule_time(now, delay, self.rerelease)
    }

    /// `useTargets` delay routing.
    pub fn use_targets_delayed(&self, delay: f64, ignore: bool) -> bool {
        use_targets_delayed(delay, ignore)
    }

    /// `monsterTarget` notarget gate.
    pub fn monster_notarget(&self, flags: i32) -> bool {
        monster_notarget(flags, self.rerelease)
    }

    /// `canDamage` sequencing: primary trace, then corner fallback.
    /// `trace` returns fraction; 1.0 means unblocked. `hits_target` reports
    /// whether the primary trace hit the target actor.
    pub fn can_damage(
        &self,
        host: &dyn Q2EntityServicesHost,
        target: u32,
        inflictor: u32,
        source: [f64; 3],
        target_origin: [f64; 3],
        target_bounds: ([f64; 3], [f64; 3]),
        push_motion: bool,
    ) -> bool {
        let destination = can_damage_destination(target_origin, target_bounds.0, target_bounds.1, push_motion);
        let fraction = host.trace_fraction(source, destination, Some(inflictor), MASK_SOLID);
        if fraction >= 1.0 {
            return true;
        }
        if host.trace_hits_target(source, destination, target, inflictor, MASK_SOLID) {
            return true;
        }
        if !can_damage_needs_corners(push_motion) {
            return false;
        }
        for corner in CAN_DAMAGE_CORNERS {
            let end = [
                destination[0] + corner.0,
                destination[1] + corner.1,
                destination[2] + corner.2,
            ];
            if host.trace_fraction(source, end, Some(inflictor), MASK_SOLID) >= 1.0 {
                return true;
            }
        }
        false
    }

    /// `radiusDamage` point computation (center-distance).
    pub fn radius_points_for(
        &self,
        damage: f64,
        inflictor_origin: [f64; 3],
        target_origin: [f64; 3],
        target_bounds: ([f64; 3], [f64; 3]),
        is_attacker_self: bool,
    ) -> i32 {
        let center = [
            target_origin[0] + (target_bounds.0[0] + target_bounds.1[0]) * 0.5,
            target_origin[1] + (target_bounds.0[1] + target_bounds.1[1]) * 0.5,
            target_origin[2] + (target_bounds.0[2] + target_bounds.1[2]) * 0.5,
        ];
        let distance = ((center[0] - inflictor_origin[0]).powi(2)
            + (center[1] - inflictor_origin[1]).powi(2)
            + (center[2] - inflictor_origin[2]).powi(2))
        .sqrt();
        radius_points(damage, distance, is_attacker_self)
    }
}

// ---------------------------------------------------------------------------
// In-memory host (`MockQ2ServicesHost`, like `MockQ1Host` in `q1_runtime`):
// owns the world state `Q2EntityServicesHost` reads — seeded `random`,
// live actor set, source slots, motions, origins and bounds — and records
// the trace behavior (`open` vs `blocked` vs `hits`) instead of delegating
// to an engine. `Q2EntityServicesLive::can_damage` executes against it.
// ---------------------------------------------------------------------------

use std::collections::{HashMap, HashSet};

/// In-memory `Q2EntityServicesHost`.
#[derive(Debug, Default)]
pub struct MockQ2ServicesHost {
    now: f64,
    seed: u64,
    live: HashSet<u32>,
    source_slots: HashMap<u32, i32>,
    motions: HashMap<u32, &'static str>,
    origins: HashMap<u32, [f64; 3]>,
    bounds: HashMap<u32, ([f64; 3], [f64; 3])>,
    trace_open: bool,
    trace_hits: HashSet<u32>,
    max_clients: i32,
    rerelease: bool,
}

impl MockQ2ServicesHost {
    /// New host with the given clock (trace open by default).
    pub fn new(now: f64) -> Self {
        Self {
            now,
            seed: 0x1234_5678_9ABC_DEF1,
            trace_open: true,
            max_clients: 8,
            ..Self::default()
        }
    }

    /// Traces blocked (`fraction == 0`).
    pub fn with_trace_blocked(mut self) -> Self {
        self.trace_open = false;
        self
    }

    /// Traces hitting the given actors (primary-leg `canDamage` hit).
    pub fn with_trace_hits(mut self, targets: Vec<u32>) -> Self {
        self.trace_hits.extend(targets);
        self
    }

    /// Rerelease edition selector.
    pub fn with_rerelease(mut self, rerelease: bool) -> Self {
        self.rerelease = rerelease;
        self
    }

    /// Max-clients selector (freed-slot / team bookkeeping).
    pub fn with_max_clients(mut self, max_clients: i32) -> Self {
        self.max_clients = max_clients;
        self
    }

    /// Admit one actor with its motion/source/origin/bounds.
    pub fn admit(
        &mut self,
        actor: u32,
        motion: &'static str,
        source_slot: i32,
        origin: [f64; 3],
        bounds: Option<([f64; 3], [f64; 3])>,
    ) {
        self.live.insert(actor);
        self.motions.insert(actor, motion);
        self.source_slots.insert(actor, source_slot);
        self.origins.insert(actor, origin);
        if let Some(entry) = bounds {
            self.bounds.insert(actor, entry);
        }
    }

    /// Release one actor (mirrors `host.actors.onRelease`).
    pub fn release(&mut self, actor: u32) {
        self.live.remove(&actor);
        self.motions.remove(&actor);
        self.source_slots.remove(&actor);
        self.origins.remove(&actor);
        self.bounds.remove(&actor);
    }

    /// Advance the clock (tests drive schedule execution).
    pub fn set_now(&mut self, now: f64) {
        self.now = now;
    }
}

impl Q2EntityServicesHost for MockQ2ServicesHost {
    fn now(&self) -> f64 {
        self.now
    }

    fn random(&mut self) -> f64 {
        // xorshift64*, same stream shape as `MockQ1Host::random`.
        let mut state = self.seed;
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        self.seed = state;
        let raw = state.wrapping_mul(2685821657736338717);
        ((raw >> 11) as f64) / ((1u64 << 53) as f64)
    }

    fn trace_fraction(
        &self,
        _start: [f64; 3],
        _end: [f64; 3],
        _ignore: Option<u32>,
        _mask: i32,
    ) -> f64 {
        if self.trace_open {
            1.0
        } else {
            0.0
        }
    }

    fn trace_hits_target(
        &self,
        _start: [f64; 3],
        _end: [f64; 3],
        target: u32,
        _ignore: u32,
        _mask: i32,
    ) -> bool {
        self.trace_hits.contains(&target)
    }

    fn is_live(&self, actor: u32) -> bool {
        self.live.contains(&actor)
    }

    fn source_slot(&self, actor: u32) -> Option<i32> {
        self.source_slots.get(&actor).copied()
    }

    fn entity_motion(&self, actor: u32) -> &'static str {
        self.motions.get(&actor).copied().unwrap_or("stationary")
    }

    fn entity_origin(&self, actor: u32) -> Option<[f64; 3]> {
        self.origins.get(&actor).copied()
    }

    fn entity_bounds(&self, actor: u32) -> Option<([f64; 3], [f64; 3])> {
        self.bounds.get(&actor).copied()
    }

    fn max_clients(&self) -> i32 {
        self.max_clients
    }

    fn rerelease(&self) -> bool {
        self.rerelease
    }
}

// ---------------------------------------------------------------------------
// Live spawn/service wiring execution (`Q2EntityServices` in
// `src/content/q2/foundation/entity-services.ts`): allocation/attach/
// spawn/create/load orchestration, team wiring, targeting, `useTargets`,
// scheduling + callback dispatch, removal, body/presentation service
// writes, and `damage`/`canDamage`/`radiusDamage` — all executing
// in-crate over the kernels above. Handles are plain `u32`s minted by
// this service (the `Q1EntityServices` token shape); the contracts-
// `ActorId` composition with monster admission, mover plans, player
// state, and motion steppers executes in `crate::q2_runtime`
// (`Q2Foundation`) over the same kernels. Session effects (centerprint,
// sounds, visibility, diagnostics, foreign uses) are recorded as
// [`Q2ServicesEvent`]s a session host drains; world traces go through
// the installed [`Q2EntityServicesHost`].
// ---------------------------------------------------------------------------

use std::sync::Arc;

use crate::q2_callbacks::{CallbackFamily, Q2CallbackLive};
use crate::q2_entities::{
    entity_kind, inhibit_q2_spawn, integer_field, number_field, parse_q2_entities, team_name,
    vector_field, Q2EntityKind, Q2SpawnFields, TEAM_MEMBER_FLAG,
};
use crate::q2_foundation::{
    monster_definition, q2_all_monster_definitions, Q2MonsterDefinition,
    Q2_BASE_ENTITY_CLASSNAMES,
};

/// Spawn-module body (`Q2SpawnModule.spawn`): runs after `attach`.
pub type Q2SpawnFn = Arc<dyn Fn(&mut Q2EntityServices, u32) -> Result<(), String>>;
/// Think body (TS `think` callback).
pub type Q2ThinkFn = Arc<dyn Fn(&mut Q2EntityServices, u32) -> Result<(), String>>;
/// Use body (TS `use` callback: entity, other, activator).
pub type Q2UseFn =
    Arc<dyn Fn(&mut Q2EntityServices, u32, Option<u32>, Option<u32>) -> Result<(), String>>;
/// Touch/blocked body (TS `touch`/`blocked`: entity, other).
pub type Q2TouchFn = Arc<dyn Fn(&mut Q2EntityServices, u32, u32) -> Result<(), String>>;
/// Pain/die body (TS `pain`/`die`: entity, damage).
pub type Q2PainFn = Arc<dyn Fn(&mut Q2EntityServices, u32, f64) -> Result<(), String>>;

/// One session effect emitted by the service (the `host.emit` /
/// `host.diagnostic` / `host.callbacks.use` sinks, recorded in-crate).
#[derive(Clone, Debug, PartialEq)]
pub enum Q2ServicesEvent {
    /// `host.diagnostic` (unsupported spawn, self-target).
    Diagnostic(String),
    /// Centerprinted `message` for a non-monster activator.
    Centerprint { actor: u32, text: String },
    /// One-shot sound at an actor's body origin.
    Sound {
        actor: Option<u32>,
        origin: [f64; 3],
        path: String,
        channel: i32,
        volume: f64,
        attenuation: f64,
    },
    /// Visibility toggle (`show` / `remove` hide).
    Visibility { actor: u32, visible: bool },
    /// Model presentation (`show`).
    Model {
        actor: u32,
        path: String,
        frame: i32,
        skin: i32,
    },
    /// Foreign authored-target use (TS `host.callbacks.use`).
    ForeignUse {
        actor: u32,
        other: Option<u32>,
        activator: Option<u32>,
    },
    /// Foreign killtarget release (TS `host.actors.release`).
    ForeignRelease { actor: u32 },
    /// Committed damage (`damage`/`radiusDamage` sink record).
    Damage {
        target: u32,
        inflictor: u32,
        attacker: Option<u32>,
        amount: f64,
        means_of_death: i32,
        died: bool,
    },
}

/// Level counters (`level.total_secrets` etc. as kept on the service).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Q2ServicesCounters {
    pub total_secrets: i32,
    pub found_secrets: i32,
    pub total_goals: i32,
    pub found_goals: i32,
    pub total_monsters: i32,
    pub killed_monsters: i32,
    pub server_flags: i32,
}

/// Attack provenance (`attack`): post-increment sequence + source time.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServicesAttack {
    pub sequence: i32,
    pub time: f64,
    pub attacker: Option<u32>,
    pub inflictor: Option<u32>,
    pub weapon: Option<String>,
    pub means_of_death: i32,
    pub damage_flags: i32,
}

/// Weapon-target observation (TS `weaponTarget`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServicesWeaponTarget {
    pub solid: String,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub bfg_explobox: bool,
}

/// Monster-target observation (TS `monsterTarget`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServicesMonsterTarget {
    pub view_height: f64,
    pub notarget: bool,
    pub invisible: bool,
    pub light_level: f64,
}

/// Foreign authored target (TS `authoredTargets`: actors owned by other
/// providers that `useTargets`/`targetActors` still reach).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServicesAuthoredTarget {
    pub actor: u32,
    pub source_slot: i32,
    pub classname: String,
    pub targetname: String,
    pub target: String,
    pub killtarget: String,
    pub message: String,
    pub delay: f64,
}

/// Live entity continuation (TS `Q2Entity` in `host.ts`, `u32`-linked):
/// provider-owned fields plus the in-crate body/health store a session
/// host's shared tables replace through `move_body`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ServicesEntity {
    pub actor: u32,
    pub source_slot: i32,
    pub generation: u32,
    pub classname: String,
    pub spawn: Q2SpawnFields,
    pub target: String,
    pub targetname: String,
    pub killtarget: String,
    pub combat_target: String,
    pub death_target: String,
    pub health_target: String,
    pub item_target: String,
    pub message: String,
    pub model: String,
    pub model2: String,
    pub model3: String,
    pub model4: String,
    pub spawnflags: i32,
    pub delay: f64,
    pub wait: f64,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
    pub damage: i32,
    pub damage_radius: f64,
    pub radius_damage_amount: f64,
    pub health: f64,
    pub max_health: f64,
    pub can_take_damage: bool,
    pub flags: i32,
    pub frame: i32,
    pub old_frame: i32,
    pub scale: f64,
    pub alpha: f64,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub server_flags: i32,
    pub light_level: f64,
    pub power_cubes: i32,
    pub timestamp: f64,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub velocity: [f64; 3],
    pub view_height: f64,
    pub solid: String,
    pub motion: String,
    pub count: i32,
    pub noise: String,
    pub sound: String,
    pub map: String,
    pub volume: f64,
    pub attenuation: f64,
    pub random: f64,
    pub style: i32,
    pub transition_started: bool,
    pub item_dropped: bool,
    pub clip_mask: i32,
    pub projectile: bool,
    pub dodgeable: bool,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub last_attack: Option<Q2ServicesAttack>,
    pub gravity: f64,
    pub gravity_vector: [f64; 3],
    pub angular_velocity: [f64; 3],
    pub movedir: [f64; 3],
    pub bounds_min: [f64; 3],
    pub bounds_max: [f64; 3],
    pub think: Option<String>,
    pub touch: Option<String>,
    pub pain: Option<String>,
    pub die: Option<String>,
    pub use_: Option<String>,
    pub blocked: Option<String>,
    pub prethink: Option<String>,
    pub postthink: Option<String>,
    pub next_think: Option<f64>,
    pub owner: Option<u32>,
    pub enemy: Option<u32>,
    pub goal: Option<u32>,
    pub team_master: Option<u32>,
    pub team_chain: Option<u32>,
    pub chain: Option<u32>,
    pub activator: Option<u32>,
    pub visible: bool,
    pub dead: bool,
    pub gibbed: bool,
    pub monster_kind: Option<String>,
    pub current_move: String,
    pub pain_time: f64,
}

impl Q2ServicesEntity {
    /// `Q2Entity` constructor defaults: targeting/model fields from the
    /// spawn values, body at the authored origin/angles, zero bounds.
    fn blank(actor: u32, source_slot: i32, generation: u32, spawn: Q2SpawnFields) -> Self {
        let classname = spawn.classname.clone();
        let origin = vector_field(&spawn, "origin");
        let angles = if spawn.get("angles").is_some() {
            vector_field(&spawn, "angles")
        } else {
            [0.0, number_field(&spawn, "angle", 0.0), 0.0]
        };
        let field = |key: &str| spawn.get(key).unwrap_or("").to_string();
        Self {
            actor,
            source_slot,
            generation,
            target: field("target"),
            targetname: field("targetname"),
            killtarget: field("killtarget"),
            combat_target: field("combattarget"),
            death_target: field("deathtarget"),
            health_target: field("healthtarget"),
            item_target: field("itemtarget"),
            message: field("message"),
            model: field("model"),
            classname,
            spawn,
            model2: String::new(),
            model3: String::new(),
            model4: String::new(),
            spawnflags: 0,
            delay: 0.0,
            wait: 0.0,
            speed: 0.0,
            accel: 0.0,
            decel: 0.0,
            damage: 0,
            damage_radius: 0.0,
            radius_damage_amount: 0.0,
            health: 0.0,
            max_health: 0.0,
            can_take_damage: false,
            flags: 0,
            frame: 0,
            old_frame: -1,
            scale: 1.0,
            alpha: 1.0,
            skin: 0,
            effects: 0,
            render_flags: 0,
            server_flags: 0,
            light_level: 128.0,
            power_cubes: 0,
            timestamp: 0.0,
            origin,
            angles,
            velocity: [0.0, 0.0, 0.0],
            view_height: 0.0,
            solid: "none".to_string(),
            motion: "stationary".to_string(),
            count: 0,
            noise: String::new(),
            sound: String::new(),
            map: String::new(),
            volume: 0.0,
            attenuation: 0.0,
            random: 0.0,
            style: 0,
            transition_started: false,
            item_dropped: false,
            clip_mask: 0x6000003,
            projectile: false,
            dodgeable: false,
            laser_immune: false,
            damageable_target: false,
            last_attack: None,
            gravity: 1.0,
            gravity_vector: [0.0, 0.0, -1.0],
            angular_velocity: [0.0, 0.0, 0.0],
            movedir: [0.0, 0.0, 0.0],
            bounds_min: [0.0, 0.0, 0.0],
            bounds_max: [0.0, 0.0, 0.0],
            think: None,
            touch: None,
            pain: None,
            die: None,
            use_: None,
            blocked: None,
            prethink: None,
            postthink: None,
            next_think: None,
            owner: None,
            enemy: None,
            goal: None,
            team_master: None,
            team_chain: None,
            chain: None,
            activator: None,
            visible: true,
            dead: false,
            gibbed: false,
            monster_kind: None,
            current_move: String::new(),
            pain_time: 0.0,
        }
    }
}

/// Spawn report for `load` (TS `Q2SpawnReport` local-actor shape):
/// `authored` counts every parsed block, `removed_by_source` lists
/// ordinals whose spawn left no live actor, `unsupported` counts the
/// cumulative unsupported set.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Q2ServicesSpawnReport {
    pub authored: usize,
    pub inhibited: usize,
    pub spawned: usize,
    pub unsupported: usize,
    pub entities: Vec<u32>,
    pub monsters: Vec<u32>,
    pub inhibited_ordinals: Vec<usize>,
    pub unsupported_classnames: Vec<String>,
    pub removed_by_source: Vec<usize>,
}

/// Live entity services (TS `Q2EntityServices`): allocation + spawn
/// wiring, team/target wiring, scheduled callback dispatch, and the
/// damage/use service surface over the in-crate entity table.
pub struct Q2EntityServices {
    host: Box<dyn Q2EntityServicesHost>,
    entities: HashMap<u32, Q2ServicesEntity>,
    freed_slots: HashMap<i32, f64>,
    generations: HashMap<i32, u32>,
    next_source_slot: i32,
    next_handle: u32,
    sequence: i32,
    time: f64,
    max_clients: i32,
    rerelease: bool,
    deathmatch: bool,
    coop: bool,
    skill: i32,
    registered: HashSet<String>,
    unsupported: HashSet<String>,
    unsupported_actors: HashSet<u32>,
    dodge_candidates: HashSet<u32>,
    authored_targets: HashMap<u32, Q2ServicesAuthoredTarget>,
    item_names: HashMap<String, String>,
    monster_defs: Vec<Q2MonsterDefinition>,
    callbacks: Q2CallbackLive,
    spawn_bodies: HashMap<String, Q2SpawnFn>,
    think_bodies: HashMap<String, Q2ThinkFn>,
    use_bodies: HashMap<String, Q2UseFn>,
    touch_bodies: HashMap<String, Q2TouchFn>,
    pain_bodies: HashMap<String, Q2PainFn>,
    die_bodies: HashMap<String, Q2PainFn>,
    blocked_bodies: HashMap<String, Q2TouchFn>,
    current_actor: Option<u32>,
    help_changed: i32,
    disguise_violation: Option<(u32, f64)>,
    counters: Q2ServicesCounters,
    link_counts: HashMap<u32, u32>,
    events: Vec<Q2ServicesEvent>,
    scheduled_order: u64,
    schedule_sequence: HashMap<u32, u64>,
}

impl Q2EntityServices {
    /// New service over `host` (TS `constructor`): base classnames,
    /// monster definitions, and the `DelayedUse`/`G_FreeEdict`/
    /// `freeQ2Entity` built-ins are registered up front.
    pub fn new(
        host: Box<dyn Q2EntityServicesHost>,
        max_clients: i32,
        rerelease: bool,
        deathmatch: bool,
        coop: bool,
        skill: i32,
    ) -> Self {
        let mut registered: HashSet<String> = HashSet::new();
        registered.insert("worldspawn".to_string());
        registered.insert("player".to_string());
        // Internal delayed-use entity (`create("DelayedUse")` in
        // `useTargets`): TS `create` runs no spawn module, so it must
        // not raise the unsupported diagnostic.
        registered.insert("DelayedUse".to_string());
        registered.insert("monster_boss3_stand".to_string());
        registered.insert("target_actor".to_string());
        for name in Q2_BASE_ENTITY_CLASSNAMES {
            registered.insert(name.to_string());
        }
        let monster_defs = q2_all_monster_definitions(rerelease);
        for definition in &monster_defs {
            registered.insert(definition.classname.to_string());
        }
        let mut callbacks = Q2CallbackLive::new();
        let _ = callbacks.register(
            CallbackFamily::Think,
            &[
                ("Think_Delay", "Think_Delay"),
                ("G_FreeEdict", "G_FreeEdict"),
                ("freeQ2Entity", "freeQ2Entity"),
                ("monster_stand", "monster_stand"),
                ("soldier_stand", "soldier_stand"),
                ("infantry_stand", "infantry_stand"),
                ("plat_go_down", "plat_go_down"),
                ("plat_go_up", "plat_go_up"),
                ("plat_hit_bottom", "plat_hit_bottom"),
                ("plat_hit_top", "plat_hit_top"),
                ("player_think", "player_think"),
                ("worldspawn", "worldspawn"),
                ("use_touch", "use_touch"),
            ],
        );
        let _ = callbacks.register(
            CallbackFamily::Die,
            &[
                ("G_FreeEdict", "G_FreeEdict"),
                ("freeQ2Entity", "freeQ2Entity"),
                ("door_killed", "door_killed"),
            ],
        );
        let time = host.now();
        Self {
            host,
            entities: HashMap::new(),
            freed_slots: HashMap::new(),
            generations: HashMap::new(),
            next_source_slot: max_clients + 1,
            next_handle: 1,
            sequence: 0,
            time,
            max_clients,
            rerelease,
            deathmatch,
            coop,
            skill,
            registered,
            unsupported: HashSet::new(),
            unsupported_actors: HashSet::new(),
            dodge_candidates: HashSet::new(),
            authored_targets: HashMap::new(),
            item_names: HashMap::new(),
            monster_defs,
            callbacks,
            spawn_bodies: HashMap::new(),
            think_bodies: HashMap::new(),
            use_bodies: HashMap::new(),
            touch_bodies: HashMap::new(),
            pain_bodies: HashMap::new(),
            die_bodies: HashMap::new(),
            blocked_bodies: HashMap::new(),
            current_actor: None,
            help_changed: 0,
            disguise_violation: None,
            counters: Q2ServicesCounters::default(),
            link_counts: HashMap::new(),
            events: Vec::new(),
            scheduled_order: 0,
            schedule_sequence: HashMap::new(),
        }
    }

    /// New service over the in-memory mock host (open traces).
    pub fn with_mock(now: f64, max_clients: i32, rerelease: bool) -> Self {
        Self::new(
            Box::new(MockQ2ServicesHost::new(now)),
            max_clients,
            rerelease,
            false,
            false,
            1,
        )
    }

    /// Current source time (the service clock `step_time` advances).
    pub fn now(&self) -> f64 {
        self.time
    }

    /// Level counters.
    pub fn counters(&self) -> &Q2ServicesCounters {
        &self.counters
    }

    /// Mutable level counters (spawn modules bump secrets/goals).
    pub fn counters_mut(&mut self) -> &mut Q2ServicesCounters {
        &mut self.counters
    }

    /// Live entity count.
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    /// One live entity by handle.
    pub fn entity(&self, actor: u32) -> Option<&Q2ServicesEntity> {
        self.entities.get(&actor)
    }

    /// One live entity by handle, mutable (spawn-module field writes).
    pub fn entity_mut(&mut self, actor: u32) -> Option<&mut Q2ServicesEntity> {
        self.entities.get_mut(&actor)
    }

    /// Liveness (TS `host.actors.isLive`): the local table and the
    /// foreign authored-target map are the in-crate truth; the host
    /// seam additionally reports actors owned outside this service.
    pub fn is_live(&self, actor: u32) -> bool {
        self.entities.contains_key(&actor)
            || self.authored_targets.contains_key(&actor)
            || self.host.is_live(actor)
    }

    /// Recorded session effects (drain via [`Self::drain_events`]).
    pub fn events(&self) -> &[Q2ServicesEvent] {
        &self.events
    }

    /// Take the recorded session effects.
    pub fn drain_events(&mut self) -> Vec<Q2ServicesEvent> {
        std::mem::take(&mut self.events)
    }

    fn diagnostic(&mut self, message: String) {
        self.events.push(Q2ServicesEvent::Diagnostic(message));
    }

    /// Register one spawn classname (TS spawn-module registration).
    pub fn register_classname(&mut self, classname: &str) {
        self.registered.insert(classname.to_string());
    }

    /// Whether a classname has a spawn module.
    pub fn is_registered(&self, classname: &str) -> bool {
        self.registered.contains(classname)
    }

    /// Register a spawn body for a classname (also registers it).
    pub fn register_spawn(&mut self, classname: &str, body: Q2SpawnFn) {
        self.registered.insert(classname.to_string());
        self.spawn_bodies.insert(classname.to_string(), body);
    }

    /// Register a module item name (TS `Q2SpawnModule.itemName`).
    pub fn register_item_name(&mut self, classname: &str, name: &str) {
        self.item_names
            .insert(classname.to_string(), name.to_string());
    }

    /// First module item name for a classname (TS `itemName`).
    pub fn item_name(&self, classname: &str) -> Option<String> {
        self.item_names.get(classname).cloned()
    }

    /// Register callback names into the live registry
    /// (`sourceCallbacks.register`): save/restore keys + dispatch
    /// validation. Duplicate names fail closed.
    pub fn register_callbacks(
        &mut self,
        family: CallbackFamily,
        definitions: &[(&str, &str)],
    ) -> Result<(), String> {
        self.callbacks.register(family, definitions)
    }

    /// Register one trajectory projection keyed by a named touch
    /// callback (`Q2SourceCallbacks::register` trajectory leg).
    pub fn register_trajectory(&mut self, touch: &str, projector: &str) -> Result<(), String> {
        self.callbacks.register_trajectory(touch, projector)
    }

    /// `projectTrajectory` name lookup for a touch callback.
    pub fn trajectory_projector(&self, touch: &str) -> Option<String> {
        self.callbacks.project_trajectory_name(touch)
    }

    /// Register an executable think body under a save name.
    pub fn register_think(&mut self, name: &str, body: Q2ThinkFn) -> Result<(), String> {
        let is_new = !self.callbacks.contains(CallbackFamily::Think, name);
        if is_new {
            self.callbacks.register(CallbackFamily::Think, &[(name, name)])?;
        }
        self.think_bodies.insert(name.to_string(), body);
        Ok(())
    }

    /// Register an executable use body under a save name.
    pub fn register_use(&mut self, name: &str, body: Q2UseFn) -> Result<(), String> {
        let is_new = !self.callbacks.contains(CallbackFamily::Use, name);
        if is_new {
            self.callbacks.register(CallbackFamily::Use, &[(name, name)])?;
        }
        self.use_bodies.insert(name.to_string(), body);
        Ok(())
    }

    /// Register an executable touch body under a save name.
    pub fn register_touch(&mut self, name: &str, body: Q2TouchFn) -> Result<(), String> {
        let is_new = !self.callbacks.contains(CallbackFamily::Touch, name);
        if is_new {
            self.callbacks.register(CallbackFamily::Touch, &[(name, name)])?;
        }
        self.touch_bodies.insert(name.to_string(), body);
        Ok(())
    }

    /// Register an executable pain body under a save name.
    pub fn register_pain(&mut self, name: &str, body: Q2PainFn) -> Result<(), String> {
        let is_new = !self.callbacks.contains(CallbackFamily::Pain, name);
        if is_new {
            self.callbacks.register(CallbackFamily::Pain, &[(name, name)])?;
        }
        self.pain_bodies.insert(name.to_string(), body);
        Ok(())
    }

    /// Register an executable die body under a save name.
    pub fn register_die(&mut self, name: &str, body: Q2PainFn) -> Result<(), String> {
        let is_new = !self.callbacks.contains(CallbackFamily::Die, name);
        if is_new {
            self.callbacks.register(CallbackFamily::Die, &[(name, name)])?;
        }
        self.die_bodies.insert(name.to_string(), body);
        Ok(())
    }

    /// Register an executable blocked body under a save name.
    pub fn register_blocked(&mut self, name: &str, body: Q2TouchFn) -> Result<(), String> {
        let is_new = !self.callbacks.contains(CallbackFamily::Blocked, name);
        if is_new {
            self.callbacks.register(CallbackFamily::Blocked, &[(name, name)])?;
        }
        self.blocked_bodies.insert(name.to_string(), body);
        Ok(())
    }

    /// Source slot of an actor (TS `host.actors.sourceOf()?.slot`):
    /// local entity, foreign authored target, host seam, else -1.
    pub fn source_slot_of(&self, actor: u32) -> i32 {
        if let Some(entity) = self.entities.get(&actor) {
            return entity.source_slot;
        }
        if let Some(entry) = self.authored_targets.get(&actor) {
            return entry.source_slot;
        }
        self.host.source_slot(actor).unwrap_or(-1)
    }

    /// `currentActor` invoke scoping (TS `invoke` / `runActor`).
    pub fn current_actor(&self) -> Option<u32> {
        self.current_actor
    }

    /// `helpChanged` (`use_target_help` firings).
    pub fn help_changed(&self) -> i32 {
        self.help_changed
    }

    /// Record one `use_target_help` firing.
    pub fn note_help_changed(&mut self) {
        self.help_changed += 1;
    }

    /// `disguiseViolation` (actor + expiry).
    pub fn disguise_violation(&self) -> Option<(u32, f64)> {
        self.disguise_violation
    }

    /// Stamp the disguise violator (TS `level.disguise_violator`).
    pub fn set_disguise_violation(&mut self, actor: u32, until: f64) {
        self.disguise_violation = Some((actor, until));
    }

    /// Whether the disguise violator is still targetable (live and
    /// unexpired, per [`disguise_targetable`]).
    pub fn disguise_violator_targetable(&self) -> Option<u32> {
        let (actor, until) = self.disguise_violation?;
        if disguise_targetable(Some(until), self.time, self.is_live(actor)) {
            Some(actor)
        } else {
            None
        }
    }

    /// Register a foreign authored target (TS `authoredTargets`).
    pub fn register_authored_target(&mut self, target: Q2ServicesAuthoredTarget) {
        self.authored_targets.insert(target.actor, target);
    }

    /// One foreign authored target by actor.
    pub fn authored_target(&self, actor: u32) -> Option<&Q2ServicesAuthoredTarget> {
        self.authored_targets.get(&actor)
    }

    /// `allocateActor`: reusable-slot scan (worldspawn slot 0), handle
    /// mint with per-slot generation, then body creation at the
    /// authored origin/angles via `attach`'s blank record.
    fn allocate_actor(&mut self, fields: &Q2SpawnFields) -> (u32, i32, u32) {
        let freed: Vec<i32> = self.freed_slots.keys().copied().collect();
        let times: Vec<f64> = freed.iter().map(|slot| self.freed_slots[slot]).collect();
        let reusable = reusable_slot(&freed, &times, self.time);
        let slot = allocated_slot(&fields.classname, reusable, &mut self.next_source_slot);
        self.freed_slots.remove(&slot);
        let generation = *self.generations.get(&slot).unwrap_or(&0);
        self.generations.insert(slot, generation + 1);
        let handle = self.next_handle;
        self.next_handle += 1;
        (handle, slot, generation)
    }

    /// Default kind binding (TS spawn-module fallback wiring):
    /// monster definition stats + stand think, mover push/brush state,
    /// worldspawn/player/trigger thinks. Registered spawn bodies run
    /// after this and override fields (TS module `spawn`).
    fn bind_entity(&mut self, entity: &mut Q2ServicesEntity) {
        match entity_kind(&entity.classname) {
            Q2EntityKind::Monster => {
                let definition = monster_definition(&self.monster_defs, &entity.classname).copied();
                if let Some(definition) = definition {
                    entity.monster_kind = Some(definition.kind.to_string());
                    entity.model = definition.model.to_string();
                    entity.skin = definition.skin;
                    entity.scale = definition.scale;
                    entity.max_health = definition.health;
                    entity.health = definition.health;
                    entity.can_take_damage = true;
                    entity.current_move = definition.initial_move.to_string();
                    entity.view_height = 22.0;
                    entity.bounds_min = definition.bounds_min;
                    entity.bounds_max = definition.bounds_max;
                    let pain = format!("{}_pain", definition.kind);
                    let die = format!("{}_death", definition.kind);
                    entity.pain = Some(pain.clone());
                    entity.die = Some(die.clone());
                    let _ = self
                        .callbacks
                        .register(CallbackFamily::Pain, &[(&pain, pain.as_str())]);
                    let _ = self
                        .callbacks
                        .register(CallbackFamily::Die, &[(&die, die.as_str())]);
                    entity.think = Some("monster_stand".to_string());
                    self.counters.total_monsters += 1;
                }
            }
            Q2EntityKind::Mover => {
                if entity.classname == "func_plat" {
                    let raw = entity.speed;
                    entity.speed = if raw == 0.0 {
                        crate::q2_movers::plat_speed(None)
                    } else {
                        crate::q2_movers::plat_speed(Some(raw))
                    };
                } else if entity.classname == "func_door"
                    || entity.classname == "func_door_rotating"
                {
                    let raw = if entity.speed == 0.0 { 100.0 } else { entity.speed };
                    let base = crate::q2_movers::door_speed(false, false);
                    let doubled = crate::q2_movers::deathmatch_speed(base, self.deathmatch);
                    entity.speed = if raw != 100.0 && raw > 0.0 {
                        raw
                    } else {
                        doubled as f64
                    };
                }
                entity.motion = "push".to_string();
                entity.solid = "brush".to_string();
                entity.think = Some("plat_go_down".to_string());
            }
            Q2EntityKind::Worldspawn => {
                entity.think = Some("worldspawn".to_string());
            }
            Q2EntityKind::Player => {
                entity.view_height = 22.0;
                entity.think = Some("player_think".to_string());
            }
            Q2EntityKind::Trigger | Q2EntityKind::Scenery | Q2EntityKind::Turret => {
                entity.think = Some("use_touch".to_string());
            }
            Q2EntityKind::Other => {}
        }
    }

    /// `attach`: build the continuation from authored fields
    /// (targeting strings, masked spawnflags, numeric fields, `dmg`,
    /// `health`), bind kind defaults, and insert it live.
    fn attach(&mut self, handle: u32, slot: i32, generation: u32, fields: Q2SpawnFields) -> u32 {
        let mut entity = Q2ServicesEntity::blank(handle, slot, generation, fields.clone());
        entity.spawnflags = masked_spawnflags(
            integer_field(&fields, "spawnflags", 0),
            self.rerelease,
        );
        entity.delay = number_field(&fields, "delay", 0.0);
        entity.wait = number_field(&fields, "wait", 0.0);
        entity.speed = number_field(&fields, "speed", 0.0);
        entity.accel = number_field(&fields, "accel", 0.0);
        entity.decel = number_field(&fields, "decel", 0.0);
        entity.count = integer_field(&fields, "count", 0);
        entity.noise = fields.get("noise").unwrap_or("").to_string();
        entity.map = fields.get("map").unwrap_or("").to_string();
        entity.volume = number_field(&fields, "volume", 0.0);
        entity.attenuation = number_field(&fields, "attenuation", 0.0);
        entity.random = number_field(&fields, "random", 0.0);
        entity.style = integer_field(&fields, "style", 0);
        entity.damage = integer_field(&fields, "dmg", 0);
        let health = integer_field(&fields, "health", 0) as f64;
        entity.max_health = health;
        entity.health = health;
        entity.flags = 0;
        self.bind_entity(&mut entity);
        self.entities.insert(handle, entity);
        handle
    }

    /// Run the spawn-module leg for one attached entity (TS
    /// `spawnEntity`): a registered spawn body executes when present;
    /// an unregistered classname joins the unsupported set with the
    /// TS diagnostic. Returns true when a module handled it.
    pub fn spawn_entity(&mut self, actor: u32) -> bool {
        let Some((classname, ordinal)) = self
            .entities
            .get(&actor)
            .map(|entity| (entity.classname.clone(), entity.spawn.ordinal))
        else {
            return false;
        };
        if !self.is_registered(&classname) {
            self.unsupported.insert(classname.clone());
            self.unsupported_actors.insert(actor);
            self.diagnostic(format!(
                "Q2 spawn handler not yet imported: {classname} at authored entity {ordinal}"
            ));
            return false;
        }
        if let Some(body) = self.spawn_bodies.get(&classname).cloned() {
            let previous = self.current_actor;
            self.current_actor = Some(actor);
            let result = body(self, actor);
            self.current_actor = previous;
            if let Err(error) = result {
                self.diagnostic(error);
                return false;
            }
        }
        true
    }

    /// Spawn one authored field block (TS `spawn`: allocate, attach,
    /// then `spawnEntity`).
    pub fn spawn(&mut self, fields: Q2SpawnFields) -> u32 {
        let (handle, slot, generation) = self.allocate_actor(&fields);
        let actor = self.attach(handle, slot, generation, fields);
        self.spawn_entity(actor);
        actor
    }

    /// Create a runtime entity without an authored ordinal (TS
    /// `create`: no spawn module runs for it, so internal classnames
    /// like `DelayedUse` never raise the unsupported diagnostic).
    pub fn create(&mut self, classname: &str, values: Vec<(String, String)>) -> u32 {
        let fields = Q2SpawnFields {
            ordinal: usize::MAX,
            classname: classname.to_string(),
            values,
        };
        let (handle, slot, generation) = self.allocate_actor(&fields);
        self.attach(handle, slot, generation, fields)
    }

    /// Authored map admission (TS `load`): parse, keep-filter
    /// (worldspawn ordinal 0 always spawns), inhibit-gate, spawn in
    /// ordinal order, record `removedBySource` for spawns that left
    /// no live actor, then `findTeams`. Admission replacement and
    /// deathmatch `monster_` skipping execute in `Q2Foundation`.
    pub fn load(
        &mut self,
        source: &str,
        keep: Option<&HashSet<usize>>,
    ) -> Result<Q2ServicesSpawnReport, String> {
        let parsed = parse_q2_entities(source, self.rerelease)?;
        let authored = parsed.len();
        let mut report = Q2ServicesSpawnReport {
            authored,
            ..Q2ServicesSpawnReport::default()
        };
        for field in parsed {
            let ordinal = field.ordinal;
            let kept = match keep {
                None => true,
                Some(set) => ordinal == 0 || set.contains(&ordinal),
            };
            if !kept {
                continue;
            }
            if inhibit_q2_spawn(&field, self.deathmatch, self.rerelease, self.coop, self.skill) {
                report.inhibited_ordinals.push(ordinal);
                continue;
            }
            let actor = self.spawn(field);
            if !self.entities.contains_key(&actor) {
                report.removed_by_source.push(ordinal);
                continue;
            }
            report.entities.push(actor);
            if self
                .entities
                .get(&actor)
                .map(|entity| entity.monster_kind.is_some())
                .unwrap_or(false)
            {
                report.monsters.push(actor);
            }
        }
        self.find_teams();
        let mut unsupported_ids: Vec<u32> = self.unsupported_actors.iter().copied().collect();
        unsupported_ids.sort_by_key(|actor| self.source_slot_of(*actor));
        report.unsupported_classnames = unsupported_ids
            .iter()
            .filter_map(|actor| self.entities.get(actor).map(|entity| entity.classname.clone()))
            .collect();
        report.inhibited = report.inhibited_ordinals.len();
        report.spawned = report.entities.len();
        report.unsupported = report.unsupported_classnames.len();
        Ok(report)
    }

    /// Live actors in source-slot order (the `ordered` scan every
    /// team/target walk shares).
    fn ordered_actors(&self) -> Vec<u32> {
        let mut ordered: Vec<u32> = self.entities.keys().copied().collect();
        ordered.sort_by_key(|actor| (self.source_slot_of(*actor), *actor));
        ordered
    }

    /// `G_FindTeams` plus the rerelease `G_FixTeams` train repair:
    /// first unflagged member of each `team` becomes master, later
    /// members chain in slot order; flagged `func_train`s with
    /// spawnflag 8 are then re-mastered with speed propagation and
    /// `push` motion (rerelease only).
    pub fn find_teams(&mut self) {
        let ordered = self.ordered_actors();
        let team_of = |this: &Self, actor: u32| -> Option<String> {
            let entity = this.entities.get(&actor)?;
            team_name(&entity.spawn).map(|name| name.to_string())
        };
        let mut masters: Vec<u32> = Vec::new();
        for candidate in &ordered {
            if team_of(self, *candidate).is_none() {
                continue;
            }
            if self.entities[candidate].flags & TEAM_MEMBER_FLAG != 0 {
                continue;
            }
            masters.push(*candidate);
        }
        for master in masters {
            let Some(name) = team_of(self, master) else {
                continue;
            };
            if self.entities[&master].flags & TEAM_MEMBER_FLAG != 0 {
                continue;
            }
            if let Some(entity) = self.entities.get_mut(&master) {
                entity.team_master = Some(master);
                if self.rerelease {
                    entity.flags |= 0x4000000;
                }
            }
            let master_slot = self.source_slot_of(master);
            let mut chain_head = master;
            for member in &ordered {
                let member = *member;
                if member == master {
                    continue;
                }
                let eligible = team_member_eligible(
                    member == master,
                    self.source_slot_of(member),
                    master_slot,
                    team_of(self, member).as_deref() == Some(name.as_str()),
                    self.entities[&member].flags & TEAM_MEMBER_FLAG != 0,
                );
                if !eligible {
                    continue;
                }
                if let Some(previous) = self.entities.get_mut(&chain_head) {
                    previous.team_chain = Some(member);
                }
                if let Some(entity) = self.entities.get_mut(&member) {
                    entity.team_master = Some(master);
                    entity.flags |= TEAM_MEMBER_FLAG;
                }
                chain_head = member;
            }
        }
        if !self.rerelease {
            return;
        }
        let mut trains: Vec<u32> = Vec::new();
        for candidate in &ordered {
            if team_of(self, *candidate).is_none() {
                continue;
            }
            let (classname, spawnflags, flagged) = {
                let entity = &self.entities[candidate];
                (
                    entity.classname.clone(),
                    entity.spawnflags,
                    entity.flags & TEAM_MEMBER_FLAG != 0,
                )
            };
            if train_repair_applies(&classname, spawnflags, flagged) {
                trains.push(*candidate);
            }
        }
        for master in trains {
            let Some(name) = team_of(self, master) else {
                continue;
            };
            let master_speed = self.entities[&master].speed;
            if let Some(entity) = self.entities.get_mut(&master) {
                entity.team_master = Some(master);
                entity.team_chain = None;
                entity.flags = (entity.flags & !TEAM_MEMBER_FLAG) | 0x4000000;
            }
            let mut chain_head = master;
            for member in self.ordered_actors() {
                if member == master {
                    continue;
                }
                if team_of(self, member).as_deref() != Some(name.as_str()) {
                    continue;
                }
                if let Some(previous) = self.entities.get_mut(&chain_head) {
                    previous.team_chain = Some(member);
                }
                if let Some(entity) = self.entities.get_mut(&member) {
                    entity.team_master = Some(master);
                    entity.team_chain = None;
                    entity.flags = (entity.flags & !0x4000000) | TEAM_MEMBER_FLAG;
                    entity.speed = master_speed;
                }
                self.motion(member, "push");
                chain_head = member;
            }
        }
    }

    /// Walk the team chain (TS `pushTeam`): resolve through
    /// `teamMaster` first, then follow `teamChain` from the master.
    pub fn push_team(&self, actor: u32) -> Vec<u32> {
        let Some(entity) = self.entities.get(&actor) else {
            return Vec::new();
        };
        let master = entity
            .team_master
            .filter(|id| self.entities.contains_key(id))
            .unwrap_or(actor);
        let mut out: Vec<u32> = Vec::new();
        let mut current = Some(master);
        while let Some(id) = current {
            // A malformed chain (spawn-module writes) must not loop.
            if out.contains(&id) {
                break;
            }
            out.push(id);
            current = self.entities.get(&id).and_then(|entity| entity.team_chain);
        }
        out
    }

    /// Targets sharing a `targetname`, in source-slot order
    /// (TS `targets`; empty names match nothing).
    pub fn targets(&self, name: &str) -> Vec<u32> {
        if name.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<u32> = self
            .entities
            .values()
            .filter(|entity| entity.targetname == name)
            .map(|entity| entity.actor)
            .collect();
        found.sort_by_key(|actor| (self.source_slot_of(*actor), *actor));
        found
    }

    /// One random target among the first eight matches
    /// (TS `pickTarget`, via [`pick_target_index`]).
    pub fn pick_target(&mut self, name: &str) -> Option<u32> {
        let targets = self.targets(name);
        let random = self.host.random();
        let index = pick_target_index(targets.len(), random)?;
        targets.get(index).copied()
    }

    /// Live authored targets by `targetname` (TS `targetActors`:
    /// native entities plus foreign authored targets, source order).
    pub fn target_actors(&self, name: &str) -> Vec<u32> {
        if name.is_empty() {
            return Vec::new();
        }
        let mut found: Vec<u32> = Vec::new();
        for (actor, entity) in &self.entities {
            if entity.targetname == name && self.is_live(*actor) {
                found.push(*actor);
            }
        }
        for (actor, entry) in &self.authored_targets {
            if entry.targetname == name && self.is_live(*actor) {
                found.push(*actor);
            }
        }
        found.sort_by_key(|actor| (self.source_slot_of(*actor), *actor));
        found
    }

    /// The live target with the lowest source slot above `after`
    /// (TS `nextTargetActor`, non-sorting scan over native entities
    /// and foreign authored targets).
    pub fn next_target_actor(&self, name: &str, after: i32) -> Option<u32> {
        if name.is_empty() {
            return None;
        }
        let mut best: Option<(i32, u32)> = None;
        for (actor, entity) in &self.entities {
            if entity.targetname != name || !self.is_live(*actor) {
                continue;
            }
            let slot = self.source_slot_of(*actor);
            if slot > after
                && best
                    .as_ref()
                    .map(|(best_slot, _)| slot < *best_slot)
                    .unwrap_or(true)
            {
                best = Some((slot, *actor));
            }
        }
        for (actor, entry) in &self.authored_targets {
            if entry.targetname != name || !self.is_live(*actor) {
                continue;
            }
            let slot = self.source_slot_of(*actor);
            if slot > after
                && best
                    .as_ref()
                    .map(|(best_slot, _)| slot < *best_slot)
                    .unwrap_or(true)
            {
                best = Some((slot, *actor));
            }
        }
        best.map(|(_, actor)| actor)
    }

    /// Registry-release cleanup (TS `host.actors.onRelease` handler):
    /// drop unsupported/dodge/authored records, free the source slot
    /// for reuse when it is above the client range, cancel the think,
    /// and delete the continuation.
    pub fn handle_release(&mut self, actor: u32) {
        self.unsupported_actors.remove(&actor);
        self.dodge_candidates.remove(&actor);
        self.authored_targets.remove(&actor);
        self.schedule_sequence.remove(&actor);
        self.link_counts.remove(&actor);
        let slot = self.entities.get(&actor).map(|entity| entity.source_slot);
        if let Some(slot) = slot {
            if slot > self.max_clients {
                self.freed_slots.insert(slot, self.time);
            }
        }
        self.entities.remove(&actor);
    }

    /// Remove one entity (TS `remove`): unlink the body; `bodyque`
    /// and client-slot actors are never released (see
    /// [`remove_releases`]); otherwise cancel the think, hide the
    /// actor, and release it (running `handle_release` cleanup).
    pub fn remove(&mut self, actor: u32) {
        let Some((classname, source_slot)) = self
            .entities
            .get(&actor)
            .map(|entity| (entity.classname.clone(), entity.source_slot))
        else {
            return;
        };
        if !remove_releases(&classname, Some(source_slot), self.max_clients) {
            return;
        }
        self.cancel(actor);
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.visible = false;
        }
        self.events.push(Q2ServicesEvent::Visibility {
            actor,
            visible: false,
        });
        self.handle_release(actor);
    }

    /// Register a dodgeable projectile (TS `markDodgeable`).
    pub fn mark_dodgeable(&mut self, actor: u32) {
        self.dodge_candidates.insert(actor);
    }

    /// Live dodgeable projectiles (TS `dodgeables`): stale members
    /// (released, or no longer projectile+dodgeable) drop as found.
    pub fn dodgeables(&mut self) -> Vec<u32> {
        let candidates: Vec<u32> = self.dodge_candidates.iter().copied().collect();
        let mut live: Vec<u32> = Vec::new();
        for actor in candidates {
            let keep = self
                .entities
                .get(&actor)
                .map(|entity| dodgeable_live(true, entity.projectile, entity.dodgeable))
                .unwrap_or(false);
            if keep {
                live.push(actor);
            } else {
                self.dodge_candidates.remove(&actor);
            }
        }
        live.sort_by_key(|actor| (self.source_slot_of(*actor), *actor));
        live
    }

    /// Schedule a think (TS `schedule`): rerelease millisecond
    /// rounding via [`schedule_time`]; re-scheduling replaces the
    /// pending think and its due time.
    pub fn schedule(&mut self, actor: u32, delay: f64, think: &str) {
        let due = crate::q2_entity_services::schedule_time(self.time, delay, self.rerelease);
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.think = Some(think.to_string());
            entity.next_think = Some(due);
        }
        self.scheduled_order += 1;
        let order = self.scheduled_order;
        self.schedule_sequence.insert(actor, order);
    }

    /// Cancel a scheduled think (TS `cancel`).
    pub fn cancel(&mut self, actor: u32) {
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.think = None;
            entity.next_think = None;
        }
        self.schedule_sequence.remove(&actor);
    }

    /// `runActor`/`invoke`: run `body` with `currentActor` scoped to
    /// `actor`, restoring the previous value afterwards.
    pub fn run_actor_with<F>(&mut self, actor: u32, body: F) -> Result<(), String>
    where
        F: FnOnce(&mut Self) -> Result<(), String>,
    {
        let previous = self.current_actor;
        self.current_actor = Some(actor);
        let result = body(self);
        self.current_actor = previous;
        result
    }

    /// Scheduled-think dispatch (TS `bindCallbacks` think wrapper:
    /// clears `nextThink`, scopes `currentActor`, resolves the save
    /// name). Built-ins: `Think_Delay` re-fires `useTargets`;
    /// `G_FreeEdict`/`freeQ2Entity` remove. A registered name with no
    /// installed body completes as a no-op (name-only handler, the
    /// `Q2Foundation` world default); an unregistered name fails
    /// closed. Returns true when a think ran.
    pub fn dispatch_think(&mut self, actor: u32) -> Result<bool, String> {
        let Some(name) = self.entities.get(&actor).and_then(|entity| entity.think.clone())
        else {
            return Ok(false);
        };
        if let Some(entity) = self.entities.get_mut(&actor) {
            entity.next_think = None;
        }
        self.schedule_sequence.remove(&actor);
        if name == "Think_Delay" {
            self.delayed_use(actor)?;
            return Ok(true);
        }
        if name == "G_FreeEdict" || name == "freeQ2Entity" {
            self.remove(actor);
            return Ok(true);
        }
        if let Some(body) = self.think_bodies.get(&name).cloned() {
            self.run_actor_with(actor, move |this| body(this, actor))?;
            return Ok(true);
        }
        if self.callbacks.contains(CallbackFamily::Think, &name) {
            return Ok(true);
        }
        Err(self
            .callbacks
            .resolve(CallbackFamily::Think, &name)
            .err()
            .unwrap_or_else(|| format!("Q2 think callback is not registered: {name}")))
    }

    /// Registry-resolved use dispatch (TS `use?.(...)`).
    pub fn dispatch_use(
        &mut self,
        actor: u32,
        other: Option<u32>,
        activator: Option<u32>,
    ) -> Result<(), String> {
        let Some(name) = self.entities.get(&actor).and_then(|entity| entity.use_.clone())
        else {
            return Ok(());
        };
        if let Some(body) = self.use_bodies.get(&name).cloned() {
            return self.run_actor_with(actor, move |this| body(this, actor, other, activator));
        }
        self.callbacks.resolve(CallbackFamily::Use, &name)?;
        Ok(())
    }

    /// Registry-resolved touch dispatch (TS `touch?.(...)`).
    pub fn dispatch_touch(&mut self, actor: u32, other: u32) -> Result<(), String> {
        let Some(name) = self.entities.get(&actor).and_then(|entity| entity.touch.clone())
        else {
            return Ok(());
        };
        if let Some(body) = self.touch_bodies.get(&name).cloned() {
            return self.run_actor_with(actor, move |this| body(this, actor, other));
        }
        self.callbacks.resolve(CallbackFamily::Touch, &name)?;
        Ok(())
    }

    /// Registry-resolved pain dispatch (TS `pain?.(...)`).
    pub fn dispatch_pain(&mut self, actor: u32, damage: f64) -> Result<(), String> {
        let Some(name) = self.entities.get(&actor).and_then(|entity| entity.pain.clone())
        else {
            return Ok(());
        };
        if let Some(body) = self.pain_bodies.get(&name).cloned() {
            return self.run_actor_with(actor, move |this| body(this, actor, damage));
        }
        self.callbacks.resolve(CallbackFamily::Pain, &name)?;
        Ok(())
    }

    /// Registry-resolved die dispatch (TS `die?.(...)`).
    pub fn dispatch_die(&mut self, actor: u32, damage: f64) -> Result<(), String> {
        let Some(name) = self.entities.get(&actor).and_then(|entity| entity.die.clone()) else {
            return Ok(());
        };
        if name == "G_FreeEdict" || name == "freeQ2Entity" {
            self.remove(actor);
            return Ok(());
        }
        if let Some(body) = self.die_bodies.get(&name).cloned() {
            return self.run_actor_with(actor, move |this| body(this, actor, damage));
        }
        self.callbacks.resolve(CallbackFamily::Die, &name)?;
        Ok(())
    }

    /// Registry-resolved blocked dispatch (TS `blocked?.(...)`).
    pub fn dispatch_blocked(&mut self, actor: u32, other: u32) -> Result<(), String> {
        let Some(name) = self
            .entities
            .get(&actor)
            .and_then(|entity| entity.blocked.clone())
        else {
            return Ok(());
        };
        if let Some(body) = self.blocked_bodies.get(&name).cloned() {
            return self.run_actor_with(actor, move |this| body(this, actor, other));
        }
        self.callbacks.resolve(CallbackFamily::Blocked, &name)?;
        Ok(())
    }

    /// Dispatch one named think-family body with invoke scoping
    /// (the `prethink`/`postthink` shape: `nextThink` is untouched).
    pub fn dispatch_named_think(&mut self, actor: u32, name: &str) -> Result<(), String> {
        let name = name.to_string();
        if let Some(body) = self.think_bodies.get(&name).cloned() {
            return self.run_actor_with(actor, move |this| body(this, actor));
        }
        self.callbacks.resolve(CallbackFamily::Think, &name)?;
        Ok(())
    }

    /// `prePhysics`: invoke the entity's `prethink` when bound.
    pub fn pre_physics(&mut self, actor: u32) -> Result<(), String> {
        let Some(name) = self
            .entities
            .get(&actor)
            .and_then(|entity| entity.prethink.clone())
        else {
            return Ok(());
        };
        self.dispatch_named_think(actor, &name)
    }

    /// `postPhysics`: invoke the entity's `postthink` when bound.
    pub fn post_physics(&mut self, actor: u32) -> Result<(), String> {
        let Some(name) = self
            .entities
            .get(&actor)
            .and_then(|entity| entity.postthink.clone())
        else {
            return Ok(());
        };
        self.dispatch_named_think(actor, &name)
    }

    /// Fire due thinks up to `to`, in due/schedule/source order,
    /// through `dispatch_think`; returns the number fired. The
    /// service clock advances to each due time, then to `to`.
    pub fn step_time(&mut self, to: f64) -> Result<usize, String> {
        if self.current_actor.is_some() {
            return Err("Q2 source saves require a completed callback boundary".to_string());
        }
        let mut fired = 0usize;
        loop {
            let mut best: Option<(f64, u64, i32, u32)> = None;
            for (actor, entity) in &self.entities {
                let Some(due) = entity.next_think else {
                    continue;
                };
                if due > to {
                    continue;
                }
                let order = self.schedule_sequence.get(actor).copied().unwrap_or(u64::MAX);
                let slot = entity.source_slot;
                let better = match &best {
                    None => true,
                    Some((best_due, best_order, best_slot, _)) => {
                        due < *best_due
                            || (due == *best_due
                                && (order < *best_order
                                    || (order == *best_order && slot < *best_slot)))
                    }
                };
                if better {
                    best = Some((due, order, slot, *actor));
                }
            }
            let Some((due, _, _, actor)) = best else {
                break;
            };
            self.time = due;
            self.dispatch_think(actor)?;
            fired += 1;
            if fired > 1_000_000 {
                return Err("Q2 think step budget exceeded".to_string());
            }
        }
        self.time = to;
        Ok(fired)
    }

    /// `useTargets`: delayed `DelayedUse` thought routing,
    /// message/sound emit, killtargets, then next-slot `target`
    /// traversal with `dispatch_use` (self-target diagnostic +
    /// areaportal skip). Foreign authored targets are reached as
    /// subjects too (TS `AuthoredTarget`).
    pub fn use_targets(
        &mut self,
        actor: u32,
        activator: Option<u32>,
        ignore_delay: bool,
    ) -> Result<(), String> {
        let snapshot = self
            .entities
            .get(&actor)
            .map(|entity| {
                (
                    entity.classname.clone(),
                    entity.delay,
                    entity.message.clone(),
                    entity.target.clone(),
                    entity.killtarget.clone(),
                    integer_field(&entity.spawn, "sounds", 0),
                )
            })
            .or_else(|| {
                self.authored_targets.get(&actor).map(|entry| {
                    (
                        entry.classname.clone(),
                        entry.delay,
                        entry.message.clone(),
                        entry.target.clone(),
                        entry.killtarget.clone(),
                        0,
                    )
                })
            });
        let Some((classname, delay, message, target, killtarget, sounds)) = snapshot else {
            return Ok(());
        };
        if use_targets_delayed(delay, ignore_delay) {
            let delayed = self.create(
                "DelayedUse",
                vec![
                    ("message".to_string(), message.clone()),
                    ("target".to_string(), target.clone()),
                    ("killtarget".to_string(), killtarget.clone()),
                ],
            );
            if let Some(entity) = self.entities.get_mut(&delayed) {
                entity.activator = activator;
            }
            self.schedule(delayed, delay, "Think_Delay");
            return Ok(());
        }
        if !message.is_empty() {
            if let Some(user) = activator {
                let is_monster = self
                    .entities
                    .get(&user)
                    .map(|entity| entity.monster_kind.is_some())
                    .unwrap_or(false);
                if !is_monster {
                    // TS: centerprint always; the talk sound only
                    // when the activator has a shared body.
                    self.events.push(Q2ServicesEvent::Centerprint {
                        actor: user,
                        text: message.clone(),
                    });
                    if let Some(origin) = self.body_of(user).map(|body| body.0) {
                        let noise = self
                            .entities
                            .get(&actor)
                            .map(|entity| entity.noise.clone())
                            .unwrap_or_default();
                        let path = noise_index(&classname, sounds, Some(&noise));
                        self.events.push(Q2ServicesEvent::Sound {
                            actor: Some(user),
                            origin,
                            path: path.to_string(),
                            channel: 0,
                            volume: 1.0,
                            attenuation: 1.0,
                        });
                    }
                }
            }
        }
        // Killtargets (TS `targetActors(killtarget)`): native
        // entities remove; foreign authored targets release.
        for victim in self.target_actors(&killtarget) {
            if self.entities.contains_key(&victim) {
                self.remove(victim);
            } else if self.authored_targets.contains_key(&victim) {
                if self.is_live(victim) {
                    self.events.push(Q2ServicesEvent::ForeignRelease { actor: victim });
                }
                self.authored_targets.remove(&victim);
            }
            if !self.is_live(actor) {
                return Ok(());
            }
        }
        let mut after: i32 = -1;
        loop {
            let Some(next) = self.next_target_actor(&target, after) else {
                break;
            };
            after = self.source_slot_of(next);
            if next == actor {
                self.diagnostic(format!("Q2 {classname} targets itself"));
            } else {
                let target_class = self
                    .entities
                    .get(&next)
                    .map(|entity| entity.classname.clone())
                    .or_else(|| {
                        self.authored_targets
                            .get(&next)
                            .map(|entry| entry.classname.clone())
                    })
                    .unwrap_or_default();
                if !areaportal_skip(&target_class, &classname) {
                    if self.entities.contains_key(&next) {
                        self.dispatch_use(next, Some(actor), activator)?;
                    } else if self.authored_targets.contains_key(&next) {
                        self.events.push(Q2ServicesEvent::ForeignUse {
                            actor: next,
                            other: Some(actor),
                            activator,
                        });
                    }
                }
            }
            if !self.is_live(actor) {
                break;
            }
        }
        Ok(())
    }

    /// `Think_Delay` (`delayedUse`): re-fire `useTargets` ignoring
    /// the delay, then remove the thought entity.
    fn delayed_use(&mut self, actor: u32) -> Result<(), String> {
        let activator = self.entities.get(&actor).and_then(|entity| entity.activator);
        self.use_targets(actor, activator, true)?;
        self.remove(actor);
        Ok(())
    }

    /// Body truth for one actor: `(origin, velocity)` (TS `body`;
    /// `None` for released/unknown actors).
    pub fn body_of(&self, actor: u32) -> Option<([f64; 3], [f64; 3])> {
        self.entities
            .get(&actor)
            .map(|entity| (entity.origin, entity.velocity))
    }

    /// `move` (TS `move(entity, changes, link)`): partial body write,
    /// then optionally link. Returns false for unknown actors.
    pub fn move_body(
        &mut self,
        actor: u32,
        origin: Option<[f64; 3]>,
        velocity: Option<[f64; 3]>,
        link: bool,
    ) -> bool {
        let Some(entity) = self.entities.get_mut(&actor) else {
            return false;
        };
        if let Some(value) = origin {
            entity.origin = value;
        }
        if let Some(value) = velocity {
            entity.velocity = value;
        }
        if link {
            *self.link_counts.entry(actor).or_insert(0) += 1;
        }
        true
    }

    /// Bounds write (the `move` bounds leg spawn modules use to size
    /// an actor before `solid`/`link`).
    pub fn set_bounds(&mut self, actor: u32, min: [f64; 3], max: [f64; 3], link: bool) -> bool {
        let Some(entity) = self.entities.get_mut(&actor) else {
            return false;
        };
        entity.bounds_min = min;
        entity.bounds_max = max;
        if link {
            *self.link_counts.entry(actor).or_insert(0) += 1;
        }
        true
    }

    /// `link`: link the body into spatial queries (link-counted).
    pub fn link(&mut self, actor: u32) -> bool {
        if !self.entities.contains_key(&actor) {
            return false;
        }
        *self.link_counts.entry(actor).or_insert(0) += 1;
        true
    }

    /// Body link count (`BodyTable.linkCount` analogue).
    pub fn link_count(&self, actor: u32) -> u32 {
        self.link_counts.get(&actor).copied().unwrap_or(0)
    }

    /// `solid` (TS `solid`): set the solid kind and link. (Inline
    /// `*N` model bounds adoption needs the host model table and
    /// executes in `Q2Foundation::solid`.)
    pub fn solid(&mut self, actor: u32, solid: &str) -> bool {
        let Some(entity) = self.entities.get_mut(&actor) else {
            return false;
        };
        entity.solid = solid.to_string();
        self.link(actor)
    }

    /// `motion` (TS `motion`): set the movement kind (`push`,
    /// `stationary`, ...). The full `Q2Motion` record submission to
    /// a movement provider executes in `Q2Foundation::motion`.
    pub fn motion(&mut self, actor: u32, kind: &str) -> bool {
        let Some(entity) = self.entities.get_mut(&actor) else {
            return false;
        };
        entity.motion = kind.to_string();
        true
    }

    /// `show` (TS `show`): model event then visibility.
    pub fn show(&mut self, actor: u32) -> bool {
        let Some(entity) = self.entities.get(&actor) else {
            return false;
        };
        let (path, frame, skin, visible) =
            (entity.model.clone(), entity.frame, entity.skin, entity.visible);
        self.events.push(Q2ServicesEvent::Model {
            actor,
            path,
            frame,
            skin,
        });
        self.events.push(Q2ServicesEvent::Visibility { actor, visible });
        true
    }

    /// `sound`: one-shot sound with TS defaults (channel 2).
    pub fn sound(&mut self, actor: u32, path: &str) -> bool {
        self.sound_full(actor, path, 2, 1.0, 1.0)
    }

    /// `sound(entity, path, channel, volume, attenuation)` at the
    /// body origin.
    pub fn sound_full(
        &mut self,
        actor: u32,
        path: &str,
        channel: i32,
        volume: f64,
        attenuation: f64,
    ) -> bool {
        let Some(origin) = self.body_of(actor).map(|body| body.0) else {
            return false;
        };
        self.events.push(Q2ServicesEvent::Sound {
            actor: Some(actor),
            origin,
            path: path.to_string(),
            channel,
            volume,
            attenuation,
        });
        true
    }

    /// `attack(inflictor, attacker, meansOfDeath, flags, weapon)`:
    /// post-increment sequence stamped at the source time.
    pub fn attack(
        &mut self,
        inflictor: u32,
        attacker: Option<u32>,
        means_of_death: i32,
        flags: i32,
        weapon: Option<String>,
    ) -> Q2ServicesAttack {
        let attack = Q2ServicesAttack {
            sequence: self.sequence,
            time: self.time,
            attacker,
            inflictor: Some(inflictor),
            weapon,
            means_of_death,
            damage_flags: flags,
        };
        self.sequence += 1;
        attack
    }

    /// `damage(target, inflictor, attacker, amount, ..., meansOfDeath,
    /// flags, weapon)`: stamp `lastAttack`, subtract health, dispatch
    /// `pain` or (lethal) `die` + gib bookkeeping. Returns true when
    /// the target died. Combat-authority armor/knockback legs execute
    /// in `Q2Foundation::damage_full`.
    pub fn damage(
        &mut self,
        target: u32,
        inflictor: u32,
        attacker: Option<u32>,
        amount: f64,
        means_of_death: i32,
        flags: i32,
        weapon: Option<String>,
    ) -> bool {
        let attack = self.attack(inflictor, attacker, means_of_death, flags, weapon);
        let Some((dead, is_monster, classname)) = self.entities.get(&target).map(|entity| {
            (
                entity.dead,
                entity.monster_kind.is_some(),
                entity.classname.clone(),
            )
        }) else {
            return false;
        };
        if dead {
            return false;
        }
        if let Some(entity) = self.entities.get_mut(&target) {
            entity.last_attack = Some(attack);
            entity.health -= amount;
        }
        let health = self.entities.get(&target).map(|entity| entity.health).unwrap_or(0.0);
        let died = health <= 0.0;
        if died {
            let gib_health = monster_definition(&self.monster_defs, &classname)
                .map(|definition| definition.gib_health)
                .unwrap_or(-40.0);
            if let Some(entity) = self.entities.get_mut(&target) {
                entity.dead = true;
                if entity.health <= gib_health {
                    entity.gibbed = true;
                }
            }
            if is_monster {
                self.counters.killed_monsters += 1;
            }
            let _ = self.dispatch_die(target, amount);
        } else {
            let _ = self.dispatch_pain(target, amount);
        }
        self.events.push(Q2ServicesEvent::Damage {
            target,
            inflictor,
            attacker,
            amount,
            means_of_death,
            died,
        });
        died
    }

    /// `canDamage`: push-motion center destination, primary trace,
    /// target-hit check, then the four corner fallbacks for non-push
    /// targets (kernels [`can_damage_destination`] /
    /// [`can_damage_needs_corners`] over the host trace seam).
    pub fn can_damage(&self, target: u32, inflictor: u32) -> bool {
        let Some(target_entity) = self.entities.get(&target) else {
            return false;
        };
        let Some(source) = self
            .entities
            .get(&inflictor)
            .map(|entity| entity.origin)
            .or_else(|| self.host.entity_origin(inflictor))
        else {
            return false;
        };
        let push = target_entity.motion == "push";
        let destination = can_damage_destination(
            target_entity.origin,
            target_entity.bounds_min,
            target_entity.bounds_max,
            push,
        );
        if self
            .host
            .trace_fraction(source, destination, Some(inflictor), MASK_SOLID)
            >= 1.0
        {
            return true;
        }
        if self
            .host
            .trace_hits_target(source, destination, target, inflictor, MASK_SOLID)
        {
            return true;
        }
        if !can_damage_needs_corners(push) {
            return false;
        }
        for corner in CAN_DAMAGE_CORNERS {
            let end = [
                destination[0] + corner.0,
                destination[1] + corner.1,
                destination[2] + corner.2,
            ];
            if self
                .host
                .trace_fraction(source, end, Some(inflictor), MASK_SOLID)
                >= 1.0
            {
                return true;
            }
        }
        false
    }

    /// `radiusDamage`: scan live entities within `radius` of the
    /// inflictor origin (source order), gate on damageability and
    /// `canDamage`, and submit truncated center-distance points
    /// ([`radius_points`], half for the attacker) with
    /// `damageFlags | 1` ([`radius_flags`]).
    #[allow(clippy::too_many_arguments)]
    pub fn radius_damage(
        &mut self,
        inflictor: u32,
        attacker: Option<u32>,
        damage: f64,
        ignore: Option<u32>,
        radius: f64,
        means_of_death: i32,
        flags: i32,
        weapon: Option<String>,
    ) {
        let Some(origin) = self
            .entities
            .get(&inflictor)
            .map(|entity| entity.origin)
            .or_else(|| self.host.entity_origin(inflictor))
        else {
            return;
        };
        let mut targets: Vec<u32> = Vec::new();
        for (actor, entity) in &self.entities {
            let dx = entity.origin[0] - origin[0];
            let dy = entity.origin[1] - origin[1];
            let dz = entity.origin[2] - origin[2];
            if (dx * dx + dy * dy + dz * dz).sqrt() <= radius {
                targets.push(*actor);
            }
        }
        targets.sort_by_key(|actor| (self.source_slot_of(*actor), *actor));
        for target in targets {
            if ignore == Some(target) {
                continue;
            }
            let Some((damageable, center_origin, bounds_min, bounds_max)) =
                self.entities.get(&target).map(|entity| {
                    (
                        entity.can_take_damage || entity.max_health > 0.0,
                        entity.origin,
                        entity.bounds_min,
                        entity.bounds_max,
                    )
                })
            else {
                continue;
            };
            if !damageable {
                continue;
            }
            let center = [
                center_origin[0] + (bounds_min[0] + bounds_max[0]) * 0.5,
                center_origin[1] + (bounds_min[1] + bounds_max[1]) * 0.5,
                center_origin[2] + (bounds_min[2] + bounds_max[2]) * 0.5,
            ];
            let distance = ((center[0] - origin[0]).powi(2)
                + (center[1] - origin[1]).powi(2)
                + (center[2] - origin[2]).powi(2))
            .sqrt();
            let points = radius_points(damage, distance, attacker == Some(target));
            if !radius_eligible(points, self.can_damage(target, inflictor)) {
                continue;
            }
            self.damage(
                target,
                inflictor,
                attacker,
                (points as f64).trunc(),
                means_of_death,
                radius_flags(flags),
                weapon.clone(),
            );
        }
    }

    /// Weapon-target observation (TS `weaponTarget`): `misc_explobox`
    /// is the BFG explobox; `None` for dead/unknown actors.
    pub fn weapon_target(&self, actor: u32) -> Option<Q2ServicesWeaponTarget> {
        self.entities.get(&actor).map(|entity| Q2ServicesWeaponTarget {
            solid: entity.solid.clone(),
            laser_immune: entity.laser_immune,
            damageable_target: entity.damageable_target,
            bfg_explobox: entity.classname == "misc_explobox",
        })
    }

    /// Monster-target observation (TS `monsterTarget`): notarget via
    /// [`monster_notarget`] (flag 32, rerelease also `0x1008000`).
    pub fn monster_target(&self, actor: Option<u32>) -> Option<Q2ServicesMonsterTarget> {
        let actor = actor?;
        self.entities.get(&actor).map(|entity| Q2ServicesMonsterTarget {
            view_height: entity.view_height,
            notarget: monster_notarget(entity.flags, self.rerelease),
            invisible: !entity.visible,
            light_level: entity.light_level,
        })
    }
}

/// Checkpoint of the live service (TS `Q2EntityServices::capture`
/// local shape): allocation cursors, counters, and every entity
/// continuation in source-slot order. Callback bodies stay with the
/// process (save keys are the registry names, validated on both
/// capture and restore exactly like TS `name()`/`resolve()`).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2EntityServicesCheckpoint {
    pub next_source_slot: i32,
    pub sequence: i32,
    /// `(source_slot, freed_time)` in slot order.
    pub freed_slots: Vec<(i32, f64)>,
    pub counters: Q2ServicesCounters,
    pub entities: Vec<Q2ServicesEntity>,
}

impl Q2EntityServices {
    /// Validate one callback save name; `None` saves as `None`,
    /// unregistered names fail closed.
    fn checkpoint_callback(
        &self,
        family: CallbackFamily,
        name: Option<&str>,
    ) -> Result<(), String> {
        match name {
            None => Ok(()),
            Some(value) => self.callbacks.resolve(family, value).map(|_| ()),
        }
    }

    fn validate_entity_callbacks(&self, entity: &Q2ServicesEntity) -> Result<(), String> {
        self.checkpoint_callback(CallbackFamily::Think, entity.think.as_deref())?;
        self.checkpoint_callback(CallbackFamily::Think, entity.prethink.as_deref())?;
        self.checkpoint_callback(CallbackFamily::Think, entity.postthink.as_deref())?;
        self.checkpoint_callback(CallbackFamily::Use, entity.use_.as_deref())?;
        self.checkpoint_callback(CallbackFamily::Touch, entity.touch.as_deref())?;
        self.checkpoint_callback(CallbackFamily::Pain, entity.pain.as_deref())?;
        self.checkpoint_callback(CallbackFamily::Die, entity.die.as_deref())?;
        self.checkpoint_callback(CallbackFamily::Blocked, entity.blocked.as_deref())?;
        Ok(())
    }

    /// `capture`: entity continuations in source order with callback
    /// names from the live registry (unnamed handlers fail closed;
    /// a mid-callback capture is refused like TS).
    pub fn capture(&self) -> Result<Q2EntityServicesCheckpoint, String> {
        if self.current_actor.is_some() {
            return Err("Q2 source saves require a completed callback boundary".to_string());
        }
        let mut entities: Vec<Q2ServicesEntity> = Vec::new();
        for actor in self.ordered_actors() {
            let entity = &self.entities[&actor];
            self.validate_entity_callbacks(entity)?;
            entities.push(entity.clone());
        }
        let mut freed: Vec<(i32, f64)> =
            self.freed_slots.iter().map(|(slot, time)| (*slot, *time)).collect();
        freed.sort_by_key(|(slot, _)| *slot);
        Ok(Q2EntityServicesCheckpoint {
            next_source_slot: self.next_source_slot,
            sequence: self.sequence,
            freed_slots: freed,
            counters: self.counters,
            entities,
        })
    }

    /// `restore`: rebuild entities directly (no spawn callbacks run),
    /// re-resolve callback names, and restore the allocation cursors,
    /// freed slots, counters, and pending-think schedule order
    /// (source order, as captured). Foreign authored targets, dodge
    /// and unsupported sets reset exactly like TS `restore`.
    pub fn restore(&mut self, checkpoint: &Q2EntityServicesCheckpoint) -> Result<(), String> {
        if self.current_actor.is_some() {
            return Err("Q2 source restore requires a completed callback boundary".to_string());
        }
        for entity in &checkpoint.entities {
            self.validate_entity_callbacks(entity)?;
        }
        self.entities.clear();
        self.freed_slots.clear();
        self.unsupported.clear();
        self.unsupported_actors.clear();
        self.dodge_candidates.clear();
        self.authored_targets.clear();
        self.link_counts.clear();
        self.schedule_sequence.clear();
        self.scheduled_order = 0;
        self.next_source_slot = checkpoint.next_source_slot;
        self.sequence = checkpoint.sequence;
        self.counters = checkpoint.counters;
        for (slot, time) in &checkpoint.freed_slots {
            self.freed_slots.insert(*slot, *time);
        }
        let mut next_handle = self.next_handle;
        for entity in &checkpoint.entities {
            let actor = entity.actor;
            if actor >= next_handle {
                next_handle = actor + 1;
            }
            if entity.next_think.is_some() {
                self.scheduled_order += 1;
                let order = self.scheduled_order;
                self.schedule_sequence.insert(actor, order);
            }
            self.entities.insert(actor, entity.clone());
        }
        self.next_handle = next_handle;
        Ok(())
    }
}






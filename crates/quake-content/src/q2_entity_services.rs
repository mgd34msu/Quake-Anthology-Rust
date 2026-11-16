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

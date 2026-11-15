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

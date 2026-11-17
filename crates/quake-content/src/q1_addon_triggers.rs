// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 addon trigger kernels. Pure core of
//! `src/content/q1/addons/triggers.ts`.

/// MESSAGE_ALL flag.
pub const MESSAGE_ALL: i32 = 8388608;
/// Counter spawnflag.
pub const COUNTER_SPAWNFLAG: i32 = 1;
/// Counter sacrifice spawnflag.
pub const SACRIFICE_SPAWNFLAG: i32 = 2;
/// Counter default count.
pub const COUNTER_DEFAULT: i32 = 2;

fn f(value: f64) -> f64 {
    f32::from_le_bytes((value as f32).to_le_bytes()) as f64
}

fn vadd(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [f(a[0] + b[0]), f(a[1] + b[1]), f(a[2] + b[2])]
}

/// Counter message key for a count. The sacrifice branch interpolates
/// the count for 1..=8 (`$mg3_qc_sacricie_count_${count}_more`).
pub fn counter_message(count: i32, sacrifice: bool) -> &'static str {
    if sacrifice {
        match count {
            0 => "$mg3_qc_sacricie_count_complete",
            1 => "$mg3_qc_sacricie_count_1_more",
            2 => "$mg3_qc_sacricie_count_2_more",
            3 => "$mg3_qc_sacricie_count_3_more",
            4 => "$mg3_qc_sacricie_count_4_more",
            5 => "$mg3_qc_sacricie_count_5_more",
            6 => "$mg3_qc_sacricie_count_6_more",
            7 => "$mg3_qc_sacricie_count_7_more",
            8 => "$mg3_qc_sacricie_count_8_more",
            _ => "$mg3_qc_sacricie_count_more",
        }
    } else {
        match count {
            0 => "$qc_sequence_completed",
            1 => "$qc_one_more",
            2 => "$qc_two_more",
            3 => "$qc_three_more",
            _ => "$qc_more_go",
        }
    }
}

/// `counterMessage` gate: a non-player activator needs `MESSAGE_ALL`,
/// and spawnflag 1 suppresses the message unless forced.
pub fn counter_message_allowed(is_player: bool, spawnflags: i32, force: bool) -> bool {
    (is_player || (spawnflags & MESSAGE_ALL) != 0) && (force || (spawnflags & 1) == 0)
}

/// Outcome of one `counterUse` step. `completed` fires `multi_use`;
/// `schedule_reset` re-arms `counter_reset` after the entity delay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CounterStep {
    pub count: f64,
    pub schedule_reset: bool,
    pub completed: bool,
    pub cancel: bool,
    pub remove: bool,
}

/// `counterUse`: binary32 decrement (kept even when it goes negative),
/// completion at zero; a timed counter cancels and removes itself,
/// a plain counter with spawnflag 2 resets its count to `wait`.
pub fn counter_use_step(count: f64, wait: f64, spawnflags: i32, timed: bool, sacrifice: bool) -> CounterStep {
    let mut step = CounterStep {
        count: f(count - 1.0),
        schedule_reset: false,
        completed: false,
        cancel: false,
        remove: false,
    };
    if step.count < 0.0 {
        return step;
    }
    step.schedule_reset = timed;
    if step.count != 0.0 {
        return step;
    }
    step.completed = true;
    if timed {
        step.cancel = true;
        step.remove = true;
    } else if !sacrifice && (spawnflags & 2) != 0 {
        step.count = wait;
    }
    step
}

/// Timed counter wait (`trigger_counter_timed` sets `wait = -1`).
pub const COUNTER_TIMED_WAIT: f64 = -1.0;
/// Timed counter default delay.
pub const COUNTER_TIMED_DEFAULT_DELAY: f64 = 2.0;

/// `trigger_counter_timed` spawn defaults as (count, delay, wait);
/// the `cnt` field stores the resulting count.
pub fn counter_timed_spawn(count: f64, delay: f64) -> (f64, f64, f64) {
    (
        if count == 0.0 { COUNTER_DEFAULT as f64 } else { count },
        if delay == 0.0 { COUNTER_TIMED_DEFAULT_DELAY } else { delay },
        COUNTER_TIMED_WAIT,
    )
}

/// `trigger_counter` / `trigger_sacrifice_counter` spawn defaults as
/// (count, wait): count defaults to 2, wait to the count.
pub fn counter_spawn(count: f64, wait: f64) -> (f64, f64) {
    let count = if count == 0.0 { COUNTER_DEFAULT as f64 } else { count };
    (count, if wait == 0.0 { count } else { wait })
}
/// Repeater default wait.
pub const REPEATER_DEFAULT_WAIT: f64 = 1.0;

/// `trigger_repeater` spawn wait: defaults to 1.
pub fn repeater_wait(wait: f64) -> f64 {
    if wait == 0.0 { REPEATER_DEFAULT_WAIT } else { wait }
}

/// Repeater tick delay: `wait + pausetime * random`.
pub fn repeater_delay(wait: f64, pausetime: f64, random: f64) -> f64 {
    wait + pausetime * random
}

/// Repeater runs while spawnflag 1 is set.
pub fn repeater_active(spawnflags: i32) -> bool {
    (spawnflags & 1) != 0
}

/// `repeater_use` toggle as (spawnflags, active): flips spawnflag 1;
/// clearing it cancels the pending tick, setting it schedules one.
pub fn repeater_toggle(spawnflags: i32) -> (i32, bool) {
    let flags = spawnflags ^ 1;
    (flags, repeater_active(flags))
}

/// Shared player touch gate (multitouch, sacrifice check): the toucher
/// must be a living player.
pub fn player_touch_ok(is_player: bool, health: f64) -> bool {
    is_player && health > 0.0
}

/// Multitouch/sacrifice empty-check delay.
pub const MULTITOUCH_EMPTY_DELAY: f64 = 0.2;

/// `multitouch_touch`: the first touch on an empty trigger fires its
/// targets unless spawnflag 16 is set (the latch is set either way).
pub fn multitouch_touch_fires(wait: f64, spawnflags: i32) -> bool {
    wait == 0.0 && (spawnflags & 16) == 0
}

/// `multitouch_empty`: emptying fires the targets unless spawnflag 32.
pub fn multitouch_empty_fires(spawnflags: i32) -> bool {
    (spawnflags & 32) == 0
}

/// Explosion radius damage.
pub const EXPLOSION_DAMAGE: f64 = 120.0;
/// Colored explosion first palette entry (MG3).
pub const COLORED_EXPLOSION_START: i32 = 244;
/// Colored explosion palette length (MG3).
pub const COLORED_EXPLOSION_LENGTH: i32 = 3;

/// `trigger_explosion` damages unless spawnflag 1 is set.
pub fn explosion_damages(spawnflags: i32) -> bool {
    (spawnflags & 1) == 0
}

/// MG3 colored explosion when spawnflag 2 is set.
pub fn explosion_colored(mg3: bool, spawnflags: i32) -> bool {
    mg3 && (spawnflags & 2) != 0
}

/// Explosion use schedules while the delay is positive, else it runs
/// immediately (also the explosion repeater's first-delay branch).
pub fn explosion_delayed(delay: f64) -> bool {
    delay > 0.0
}

/// `trigger_changetarget` spawn requires target and killtarget (the
/// TS spawn throws otherwise).
pub fn changetarget_valid(target: &str, killtarget: &str) -> bool {
    !target.is_empty() && !killtarget.is_empty()
}

/// Corpse cleanup removes dead monsters.
pub fn corpse_cleanup_removes(is_monster: bool, health: f64) -> bool {
    is_monster && health <= 0.0
}

/// Rune counter gate: rune count >= required.
pub fn rune_gate(rune_count: usize, required: usize) -> bool {
    rune_count >= required
}
/// bn_relay gate table: (yes, no, bit).
pub const BN_RELAY: [(i32, i32, i32); 3] = [(1, 8, 64), (2, 16, 256), (4, 32, 128)];
/// bn_relay passes when spawnflag/flag pairs agree.
pub fn bn_relay_ok(spawnflags: i32, flags: i32) -> bool {
    BN_RELAY.iter().all(|(yes, no, bit)| {
        !((spawnflags & yes) != 0 && (flags & bit) == 0)
            && !((spawnflags & no) != 0 && (flags & bit) != 0)
    })
}

// Everything past the corpse cleanup in `triggers.ts` is MG3-only
// (`if (context.program !== "mg3") return`).

/// `trigger_always` / rune relay targets delay.
pub const RELAY_TARGETS_DELAY: f64 = 0.1;

/// Rune relay requirement: the low four spawnflag bits.
pub fn rune_relay_required(spawnflags: i32) -> i32 {
    spawnflags & 15
}

/// Rune relay passes when every required campaign flag is present.
pub fn rune_relay_ok(flags: i32, spawnflags: i32) -> bool {
    let required = rune_relay_required(spawnflags);
    (flags & required) == required
}

/// `sacrifice_check` announces the linked counter on the first touch
/// of an empty trigger while the counter still has count left (the
/// message is forced past the spawnflag 1 suppression).
pub fn sacrifice_check_announces(wait: f64, counter_count: Option<f64>) -> bool {
    wait == 0.0 && matches!(counter_count, Some(count) if count > 0.0)
}

/// Door/button rests at the top in states `top` and `up`.
pub fn door_is_top(state: &str) -> bool {
    state == "top" || state == "up"
}

/// `door_relay` skips a member whose rest state matches spawnflag 1
/// (top) or spawnflag 2 (bottom).
pub fn door_relay_skips(spawnflags: i32, top: bool) -> bool {
    (spawnflags & if top { 1 } else { 2 }) != 0
}

/// `door_group` member blocks the relay while away from its goal:
/// down with goal 0, or up with goal 1.
pub fn door_group_blocks(top: bool, goal_state: f64) -> bool {
    (!top && goal_state == 0.0) || (top && goal_state == 1.0)
}

/// `trigger_door_relay` spawn removes itself without a target.
pub fn door_relay_valid(target: &str) -> bool {
    !target.is_empty()
}

/// `trigger_doorgroup_relay` spawn also requires a category.
pub fn door_group_valid(target: &str, category: &str) -> bool {
    !target.is_empty() && !category.is_empty()
}

/// Lore per-player cooldown (`lore_active` word).
pub const LORE_COOLDOWN: f64 = 0.5;

/// `lore` touch shows the message once the cooldown has expired.
pub fn lore_shows(time: f64, lore_active: f64) -> bool {
    time > lore_active
}

/// Next `lore_active` word (stored in binary32 by `setPlayerNumber`).
pub fn lore_active_until(time: f64) -> f64 {
    f(time + LORE_COOLDOWN)
}

/// Hub `trigger_lore` spawn rewrite: a collected rune's hint becomes
/// its `_complete` form (bits 1/2/4 map to runes 1/2/3).
pub fn hub_lore_complete(message: &str, flags: i32) -> Option<&'static str> {
    match message {
        "$mg3_hub_rune1_hint" if (flags & 1) != 0 => Some("$mg3_hub_rune1_hint_complete"),
        "$mg3_hub_rune2_hint" if (flags & 2) != 0 => Some("$mg3_hub_rune2_hint_complete"),
        "$mg3_hub_rune3_hint" if (flags & 4) != 0 => Some("$mg3_hub_rune3_hint_complete"),
        _ => None,
    }
}

/// The `map4` bloody-nightmare hint is removed once any bloody
/// nightmare flag (448 = 64 | 128 | 256) is present.
pub fn lore_bloody_hint_removed(message: &str, flags: i32) -> bool {
    message == "$mg3_hint_bloody_nightmare_new" && (flags & 448) != 0
}

/// Music default track (`style` field).
pub const MUSIC_DEFAULT_STYLE: f64 = 3.0;

/// `trigger_music` spawn style: defaults to track 3.
pub fn music_style(style: f64) -> f64 {
    if style == 0.0 { MUSIC_DEFAULT_STYLE } else { style }
}

/// `music` use is a no-op while the current track already plays.
pub fn music_changes(sounds: f64, track: f64) -> bool {
    sounds != track
}

/// Heal default damage (health per touch).
pub const HEAL_DEFAULT_DAMAGE: f64 = 1.0;
/// Heal default wait between touches.
pub const HEAL_DEFAULT_WAIT: f64 = 0.1;

/// `trigger_heal` spawn defaults as (damage, wait).
pub fn heal_spawn(damage: f64, wait: f64) -> (f64, f64) {
    (
        if damage == 0.0 { HEAL_DEFAULT_DAMAGE } else { damage },
        if wait == 0.0 { HEAL_DEFAULT_WAIT } else { wait },
    )
}

/// `heal` touch runs once `attackFinished` has passed.
pub fn heal_ready(attack_finished: f64, time: f64) -> bool {
    attack_finished <= time
}

/// Healed health, clamped to max; only a living, hurt player heals
/// (the cooldown still restarts either way).
pub fn healed_health(health: f64, damage: f64, max_health: f64) -> Option<f64> {
    if health > 0.0 && health < max_health {
        Some((health + damage).min(max_health))
    } else {
        None
    }
}

/// Next heal `attackFinished` (binary32 in the TS source).
pub fn heal_next(time: f64, wait: f64) -> f64 {
    f(time + wait)
}

/// Quad touch duration; standing in the trigger refreshes it.
pub const QUAD_TOUCH_DURATION: f64 = 0.1;
/// `super_time` word set by the quad touch.
pub const QUAD_SUPER_TIME: f64 = 2.0;

/// Quad expiry after a touch (binary32 in the TS source).
pub fn quad_expires(time: f64) -> f64 {
    f(time + QUAD_TOUCH_DURATION)
}

/// The quad pickup sound plays only when no quad is still running
/// (a missing powerup reads as expiry 0).
pub fn quad_plays_sound(expires: f64, time: f64) -> bool {
    expires <= time
}

/// `kill_monster` damage: twice the target's current health.
pub fn kill_monster_damage(health: f64) -> f64 {
    health * 2.0
}

/// `trigger_relay_killmonster` spawn removes itself without both a
/// target and a targetname.
pub fn kill_monster_valid(target: &str, targetname: &str) -> bool {
    !target.is_empty() && !targetname.is_empty()
}

/// Silent teleport default height.
pub const SILENT_TELEPORT_DEFAULT_HEIGHT: f64 = -2048.0;
/// Teledeath removal delay.
pub const TELEDEATH_REMOVE_DELAY: f64 = 0.2;

/// `trigger_teleport_silent` spawn height: defaults to -2048.
pub fn silent_teleport_height(height: f64) -> f64 {
    if height == 0.0 { SILENT_TELEPORT_DEFAULT_HEIGHT } else { height }
}

/// Silent teleport z offset: a downward step lands one unit higher.
pub fn silent_teleport_offset(height: f64) -> f64 {
    height + if height < 0.0 { 1.0 } else { 0.0 }
}

/// Silent teleport destination from the toucher origin.
pub fn silent_teleport_destination(origin: [f64; 3], height: f64) -> [f64; 3] {
    vadd(origin, [0.0, 0.0, silent_teleport_offset(height)])
}

/// Teledeath bounds: the toucher bounds grown by one unit per side.
pub fn teledeath_bounds(min: [f64; 3], max: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    (vadd(min, [-1.0, -1.0, -1.0]), vadd(max, [1.0, 1.0, 1.0]))
}

/// Inclusive box overlap (`boundsOverlap`): touching faces overlap.
pub fn bounds_overlap(a_min: [f64; 3], a_max: [f64; 3], b_min: [f64; 3], b_max: [f64; 3]) -> bool {
    a_min[0] <= b_max[0]
        && a_max[0] >= b_min[0]
        && a_min[1] <= b_max[1]
        && a_max[1] >= b_min[1]
        && a_min[2] <= b_max[2]
        && a_max[2] >= b_min[2]
}

/// Bloody nightmare active campaign bit (`campaign.ts`; also
/// `q1_addon_commands::BLOODY_ACTIVE`).
pub const BLOODY_NIGHTMARE_ACTIVE: i32 = 64;
/// Axe button health (`func_axe_button` spawn).
pub const AXE_BUTTON_HEALTH: f64 = 1.0;

/// `set_skill` message to skill: "3" and "4" are both nightmare.
pub fn set_skill_for(message: &str) -> Option<i32> {
    match message {
        "0" => Some(0),
        "1" => Some(1),
        "2" => Some(2),
        "3" | "4" => Some(3),
        _ => None,
    }
}

/// `set_skill` flag transition as (flags, skill). Any message other
/// than "4" clears bloody nightmare before the skill is validated,
/// so an unknown message still clears it; "4" sets it afterwards.
pub fn set_skill_apply(flags: i32, message: &str) -> (i32, Option<i32>) {
    let mut flags = if message == "4" { flags } else { flags & !BLOODY_NIGHTMARE_ACTIVE };
    let Some(skill) = set_skill_for(message) else {
        return (flags, None);
    };
    if message == "4" {
        flags |= BLOODY_NIGHTMARE_ACTIVE;
    }
    (flags, Some(skill))
}

/// `set_skill` broadcast label for a valid message/skill pair.
pub fn set_skill_label(message: &str, skill: i32) -> &'static str {
    if message == "4" {
        "$mg3_selected_bloody_nightmare"
    } else {
        match skill {
            0 => "$mg3_hub_selected_easy",
            1 => "$mg3_hub_selected_normal",
            2 => "$mg3_hub_selected_hard",
            _ => "$mg3_hub_selected_nightmare",
        }
    }
}

/// Health relay seed health when the relay spawns dead.
pub const HEALTH_RELAY_SEED: f64 = 0.5;

/// `trigger_health_relay` spawn seeds 0.5 health at exactly zero.
pub fn health_relay_seeds(health: f64) -> bool {
    health == 0.0
}

/// Explosion repeater default wait.
pub const EXPLOSION_REPEATER_DEFAULT_WAIT: f64 = 0.8;

/// `trigger_explosion_repeater` spawn wait: defaults to 0.8.
pub fn explosion_repeater_wait(wait: f64) -> f64 {
    if wait == 0.0 { EXPLOSION_REPEATER_DEFAULT_WAIT } else { wait }
}

/// Explosion repeater reschedule delay: `wait + random * pausetime`.
pub fn explosion_repeater_delay(wait: f64, pausetime: f64, random: f64) -> f64 {
    wait + random * pausetime
}

/// Explosion repeater countdown as (count, remove): spawnflag 4
/// decrements the count per explosion and removes at zero.
pub fn explosion_repeater_step(spawnflags: i32, count: f64) -> (f64, bool) {
    if (spawnflags & 4) != 0 {
        let count = count - 1.0;
        (count, count == 0.0)
    } else {
        (count, false)
    }
}

#[cfg(test)]
mod q1_addon_triggers_tests {
    use super::*;

    #[test]
    fn messages() {
        assert_eq!(MESSAGE_ALL, 8388608);
        assert_eq!(COUNTER_SPAWNFLAG, 1);
        assert_eq!(SACRIFICE_SPAWNFLAG, 2);
        assert_eq!(COUNTER_DEFAULT, 2);
        assert_eq!(counter_message(0, false), "$qc_sequence_completed");
        assert_eq!(counter_message(0, true), "$mg3_qc_sacricie_count_complete");
        assert_eq!(counter_message(1, false), "$qc_one_more");
        assert_eq!(counter_message(2, false), "$qc_two_more");
        assert_eq!(counter_message(3, false), "$qc_three_more");
        assert_eq!(counter_message(9, false), "$qc_more_go");
        assert_eq!(counter_message(1, true), "$mg3_qc_sacricie_count_1_more");
        assert_eq!(counter_message(5, true), "$mg3_qc_sacricie_count_5_more");
        assert_eq!(counter_message(9, true), "$mg3_qc_sacricie_count_more");
    }

    #[test]
    fn gates() {
        assert!(rune_gate(4, 2));
        assert!(!rune_gate(1, 2));
        assert_eq!(BN_RELAY.len(), 3);
        assert!(bn_relay_ok(0, 0));
        assert!(bn_relay_ok(1, 64));
        assert!(!bn_relay_ok(1, 0));
        assert!(!bn_relay_ok(8, 64));
    }
}

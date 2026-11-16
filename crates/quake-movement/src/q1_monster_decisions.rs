// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 monster decisions (PF_changeyaw / PF_walkmove).
//! Pure core of `src/movement/q1/monsters.ts`: quantized-angle wrap,
//! changeyaw step, close-enough box test, swim destination adjust,
//! walk gates, and the chase-direction table, plus the
//! trace/write/link orchestration ([`MonsterServices`] host seam)
//! driving them: `changeYaw`, `checkBottom`, `moveStep`,
//! `stepDirection`, `walkMove`, `newChaseDirection`,
//! `moveToGoal`.

use crate::constants::{
    Q1_CONTENTS_EMPTY, Q1_CONTENTS_SOLID, Q1_FLAG_FLY, Q1_FLAG_ONGROUND, Q1_FLAG_SWIM, Q1_STEP_HEIGHT,
};
use crate::hull::Bounds;

/// Partial-ground flag set when a chase step is abandoned over a gap.
pub const Q1_FLAG_PARTIALGROUND: i32 = 1024;

/// `angleMod`: 65536-quantized angle wrapped to [0, 360).
pub fn angle_mod(angle: f64) -> f64 {
    (360.0 / 65536.0) * (((angle * 65536.0 / 360.0) as i32 & 65535) as f64)
}

/// `PF_changeyaw` step toward the ideal yaw, clamped to `yaw_speed`.
pub fn change_yaw_step(current: f64, ideal: f64, yaw_speed: f64) -> f64 {
    if current == ideal {
        return 0.0;
    }
    let mut movement = ideal - current;
    if ideal > current {
        if movement >= 180.0 {
            movement -= 360.0;
        }
    } else if movement <= -180.0 {
        movement += 360.0;
    }
    if movement > 0.0 {
        movement.min(yaw_speed)
    } else {
        movement.max(-yaw_speed)
    }
}

/// New yaw after a changeyaw step (caller stores it).
pub fn change_yaw_target(current: f64, ideal: f64, yaw_speed: f64) -> f64 {
    angle_mod(current + change_yaw_step(current, ideal, yaw_speed))
}

/// `closeEnough`: target box within `distance` of the self box on all axes.
pub fn close_enough(self_bounds: &Bounds, target_bounds: &Bounds, distance: f64) -> bool {
    target_bounds.min[0] <= self_bounds.max[0] + distance
        && target_bounds.max[0] >= self_bounds.min[0] - distance
        && target_bounds.min[1] <= self_bounds.max[1] + distance
        && target_bounds.max[1] >= self_bounds.min[1] - distance
        && target_bounds.min[2] <= self_bounds.max[2] + distance
        && target_bounds.max[2] >= self_bounds.min[2] - distance
}

/// Swim/fly destination z adjust from vertical error (first attempt only).
/// Returns the adjusted destination z offset applied to the base move.
pub fn swim_z_offset(vertical_error: f64) -> f64 {
    if vertical_error > 40.0 {
        -8.0
    } else if vertical_error < 30.0 {
        8.0
    } else {
        0.0
    }
}

/// Whether the step destination is a swim bail-out (contents EMPTY).
pub fn is_swim_bailout(contents: i32) -> bool {
    contents == Q1_CONTENTS_EMPTY
}

/// `walkMove`/`moveToGoal` gate: onground, fly, or swim.
pub fn is_walk_gated(flags: i32) -> bool {
    flags & (Q1_FLAG_ONGROUND as i32 | Q1_FLAG_FLY as i32 | Q1_FLAG_SWIM as i32) != 0
}

/// Swim/fly step branch flag.
pub fn is_swim_or_fly(flags: i32) -> bool {
    flags & (Q1_FLAG_SWIM as i32 | Q1_FLAG_FLY as i32) != 0
}

/// Diagonal chase direction from grid axes (southwest is 215, not 225).
pub fn chase_diagonal(first: i32, second: i32) -> i32 {
    if first == 0 {
        if second == 90 {
            45
        } else {
            315
        }
    } else if second == 90 {
        135
    } else {
        215
    }
}

/// Primary/secondary chase axes from horizontal error.
pub fn chase_axes(dx: f64, dy: f64) -> (i32, i32) {
    let first = if dx > 10.0 {
        0
    } else if dx < -10.0 {
        180
    } else {
        -1
    };
    let second = if dy < -10.0 {
        270
    } else if dy > 10.0 {
        90
    } else {
        -1
    };
    (first, second)
}

/// Whether a missed step must roll back: partial-ground keeps the move,
/// otherwise the origin is restored. Returns `true` when to keep the move.
pub fn keep_move_on_bottom_fail(partial_ground: bool) -> bool {
    partial_ground
}

/// `stepDirection` revert window: misalignment beyond 45 but inside 315.
pub fn is_misaligned(delta: f64) -> bool {
    delta > 45.0 && delta < 315.0
}

/// Trace outcome kernel view (`TraceResult` in `contracts/scene.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterTrace {
    pub fraction: f64,
    pub all_solid: bool,
    pub start_solid: bool,
    pub end: [f64; 3],
    /// Whether the trace hit ground (`trace.hit.kind !== "none"`).
    pub hit: bool,
}

/// Monster record (`Q1MonsterMoveState` kernel view).
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterState {
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub bounds: Bounds,
    pub absolute_bounds: Bounds,
    pub flags: i32,
    /// Whether the monster stands on an actor (`ground.kind === "actor"`).
    pub on_actor_ground: bool,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub enemy: Option<String>,
}

impl MonsterState {
    pub fn zero(actor_enemy: Option<String>) -> Self {
        Self {
            origin: [0.0; 3],
            angles: [0.0; 3],
            bounds: Bounds {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            absolute_bounds: Bounds {
                min: [0.0; 3],
                max: [0.0; 3],
            },
            flags: 0,
            on_actor_ground: false,
            ideal_yaw: 0.0,
            yaw_speed: 0.0,
            enemy: actor_enemy,
        }
    }
}

/// Smaller handle for the enemy target (`readTarget`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MonsterTarget {
    pub origin: [f64; 3],
    pub absolute_bounds: Bounds,
}

/// Host seam (`Q1MonsterMoveServices` in `movement/q1/monsters.ts`).
pub trait MonsterServices {
    fn trace(&self, actor: &str, start: [f64; 3], end: [f64; 3], bounds: Option<&Bounds>) -> MonsterTrace;
    fn point_contents(&self, actor: &str, point: [f64; 3]) -> i32;
    fn read(&self, actor: &str) -> Option<MonsterState>;
    fn read_target(&self, actor: &str) -> Option<MonsterTarget>;
    fn write(&mut self, actor: &str, state: MonsterState);
    fn link(&mut self, actor: &str, touch_triggers: bool);
    fn next_integer(&mut self) -> i32;
}

fn yaw_move(yaw: f64, distance: f64) -> [f64; 3] {
    let radians = yaw * std::f64::consts::PI * 2.0 / 360.0;
    [radians.cos() * distance, radians.sin() * distance, 0.0]
}

/// `PF_changeyaw` (`monsters.ts`): turn toward `idealYaw`.
pub fn change_yaw<S: MonsterServices>(services: &mut S, actor: &str) -> Option<()> {
    let state = services.read(actor)?;
    let current = angle_mod(state.angles[1]);
    if current == state.ideal_yaw {
        return Some(());
    }
    let step = change_yaw_step(current, state.ideal_yaw, state.yaw_speed);
    let mut next = state;
    next.angles[1] = angle_mod(current + step);
    services.write(actor, next);
    Some(())
}

/// `checkBottom` (`monsters.ts`): corners plus center shaft.
pub fn check_bottom<S: MonsterServices>(services: &mut S, actor: &str) -> bool {
    let Some(state) = services.read(actor) else {
        return false;
    };
    let minimum = [
        state.origin[0] + state.bounds.min[0],
        state.origin[1] + state.bounds.min[1],
        state.origin[2] + state.bounds.min[2],
    ];
    let maximum = [
        state.origin[0] + state.bounds.max[0],
        state.origin[1] + state.bounds.max[1],
        state.origin[2] + state.bounds.max[2],
    ];
    let mut easy = true;
    'corners: for &x in &[minimum[0], maximum[0]] {
        for &y in &[minimum[1], maximum[1]] {
            if services.point_contents(actor, [x, y, minimum[2] - 1.0]) != Q1_CONTENTS_SOLID {
                easy = false;
                break 'corners;
            }
        }
    }
    if easy {
        return true;
    }
    let middle = [
        (minimum[0] + maximum[0]) * 0.5,
        (minimum[1] + maximum[1]) * 0.5,
        minimum[2],
    ];
    let end_z = minimum[2] - 2.0 * Q1_STEP_HEIGHT;
    let middle_trace = services.trace(actor, middle, [middle[0], middle[1], end_z], None);
    if middle_trace.fraction == 1.0 {
        return false;
    }
    let middle_height = middle_trace.end[2];
    for &x in &[minimum[0], maximum[0]] {
        for &y in &[minimum[1], maximum[1]] {
            let corner = services.trace(actor, [x, y, minimum[2]], [x, y, end_z], None);
            if corner.fraction == 1.0 || middle_height - corner.end[2] > Q1_STEP_HEIGHT {
                return false;
            }
        }
    }
    true
}

/// `moveStep` (`monsters.ts`): swim/fly free-flight plus the
/// step-up/step-down walk branch.
pub fn move_step<S: MonsterServices>(services: &mut S, actor: &str, movement: [f64; 3], relink: bool) -> bool {
    let Some(mut state) = services.read(actor) else {
        return false;
    };
    let original = state.origin;
    if is_swim_or_fly(state.flags) {
        for attempt in 0..2 {
            let mut destination = [
                state.origin[0] + movement[0],
                state.origin[1] + movement[1],
                state.origin[2] + movement[2],
            ];
            let enemy = state.enemy.as_ref().and_then(|enemy| services.read_target(enemy));
            if attempt == 0 {
                if let Some(enemy) = enemy {
                    let dz = state.origin[2] - enemy.origin[2];
                    destination[2] += swim_z_offset(dz);
                }
            }
            let trace = services.trace(actor, state.origin, destination, Some(&state.bounds));
            if trace.fraction == 1.0 {
                if state.flags & Q1_FLAG_SWIM as i32 != 0 && is_swim_bailout(services.point_contents(actor, trace.end)) {
                    return false;
                }
                state.origin = trace.end;
                services.write(actor, state.clone());
                if relink {
                    services.link(actor, true);
                }
                return true;
            }
            if enemy.is_none() {
                break;
            }
        }
        return false;
    }
    let raised_z = state.origin[2] + movement[2] + Q1_STEP_HEIGHT;
    let start = [state.origin[0] + movement[0], state.origin[1] + movement[1], raised_z];
    let end = [start[0], start[1], raised_z - 2.0 * Q1_STEP_HEIGHT];
    let mut trace = services.trace(actor, start, end, Some(&state.bounds));
    if trace.all_solid {
        return false;
    }
    if trace.start_solid {
        let lowered = [
            start[0],
            start[1],
            start[2] - Q1_STEP_HEIGHT,
        ];
        trace = services.trace(actor, lowered, end, Some(&state.bounds));
        if trace.all_solid || trace.start_solid {
            return false;
        }
    }
    if trace.fraction == 1.0 {
        if state.flags & Q1_FLAG_PARTIALGROUND == 0 {
            return false;
        }
        state.origin = [
            state.origin[0] + movement[0],
            state.origin[1] + movement[1],
            state.origin[2] + movement[2],
        ];
        services.write(actor, state.clone());
        if relink {
            services.link(actor, true);
        }
        if let Some(mut current) = services.read(actor) {
            current.flags &= !(Q1_FLAG_ONGROUND as i32);
            services.write(actor, current);
        }
        return true;
    }
    state.origin = trace.end;
    services.write(actor, state.clone());
    if !check_bottom(services, actor) {
        if state.flags & Q1_FLAG_PARTIALGROUND != 0 {
            if relink {
                services.link(actor, true);
            }
            return true;
        }
        let mut restored = state.clone();
        restored.origin = original;
        services.write(actor, restored);
        return false;
    }
    if !trace.hit {
        panic!("Quake monster step landed without a ground hit");
    }
    let mut landed = state.clone();
    landed.flags &= !Q1_FLAG_PARTIALGROUND;
    landed.on_actor_ground = false;
    services.write(actor, landed);
    if relink {
        services.link(actor, true);
    }
    true
}

/// `stepDirection` (`monsters.ts`).
pub fn step_direction<S: MonsterServices>(services: &mut S, actor: &str, yaw: f64, distance: f64) -> bool {
    let Some(mut state) = services.read(actor) else {
        return false;
    };
    state.ideal_yaw = yaw;
    services.write(actor, state);
    change_yaw(services, actor);
    let Some(state) = services.read(actor) else {
        return false;
    };
    let original = state.origin;
    let moved = move_step(services, actor, yaw_move(yaw, distance), false);
    if let Some(state) = services.read(actor) {
        if moved && is_misaligned(state.angles[1] - state.ideal_yaw) {
            let mut reverted = state.clone();
            reverted.origin = original;
            services.write(actor, reverted);
        }
    }
    services.link(actor, true);
    moved
}

/// `walkMove` (`monsters.ts`).
pub fn walk_move<S: MonsterServices>(services: &mut S, actor: &str, yaw: f64, distance: f64) -> bool {
    let Some(state) = services.read(actor) else {
        return false;
    };
    if !is_walk_gated(state.flags) {
        return false;
    }
    move_step(services, actor, yaw_move(yaw, distance), true)
}

/// `newChaseDirection` (`monsters.ts`).
pub fn new_chase_direction<S: MonsterServices>(services: &mut S, actor: &str, goal: &str, distance: f64) {
    let Some(state) = services.read(actor) else {
        return;
    };
    let Some(enemy) = services.read_target(goal) else {
        return;
    };
    let old_direction = angle_mod(((state.ideal_yaw / 45.0) as i32) as f64 * 45.0);
    let turnaround = angle_mod(old_direction - 180.0);
    let dx = enemy.origin[0] - state.origin[0];
    let dy = enemy.origin[1] - state.origin[1];
    let (mut first, mut second) = chase_axes(dx, dy);
    let try_step = |services: &mut S, direction: i32| -> bool {
        if services.read(actor).is_none() {
            return true;
        }
        step_direction(services, actor, direction as f64, distance)
    };
    if first != -1 && second != -1 {
        let diagonal = chase_diagonal(first, second);
        if (diagonal as f64) != turnaround && try_step(services, diagonal) {
            return;
        }
    }
    if services.next_integer() & 1 != 0 || dy.abs() > dx.abs() {
        std::mem::swap(&mut first, &mut second);
    }
    if first != -1 && (first as f64) != turnaround && try_step(services, first) {
        return;
    }
    if second != -1 && (second as f64) != turnaround && try_step(services, second) {
        return;
    }
    if try_step(services, old_direction as i32) {
        return;
    }
    if services.next_integer() & 1 != 0 {
        let mut direction = 0;
        while direction <= 315 {
            if (direction as f64) != turnaround && try_step(services, direction) {
                return;
            }
            direction += 45;
        }
    } else {
        let mut direction = 315;
        while direction >= 0 {
            if (direction as f64) != turnaround && try_step(services, direction) {
                return;
            }
            direction -= 45;
        }
    }
    if try_step(services, turnaround as i32) {
        return;
    }
    if let Some(mut current) = services.read(actor) {
        current.ideal_yaw = old_direction;
        let abandoned = !check_bottom(services, actor);
        services.write(actor, current);
        if abandoned {
            if let Some(mut after) = services.read(actor) {
                after.flags |= Q1_FLAG_PARTIALGROUND;
                services.write(actor, after);
            }
        }
    }
}

/// `moveToGoal` (`monsters.ts`).
pub fn move_to_goal<S: MonsterServices>(services: &mut S, actor: &str, goal: &str, distance: f64, contact: bool) {
    let Some(state) = services.read(actor) else {
        return;
    };
    if !is_walk_gated(state.flags) {
        return;
    }
    if !contact {
        if state.enemy.is_some() {
            if let (Some(self_state), Some(target)) = (services.read(actor), services.read_target(goal)) {
                if close_enough(&self_state.absolute_bounds, &target.absolute_bounds, distance) {
                    return;
                }
            }
        }
    }
    if services.next_integer() & 3 == 1 || !step_direction(services, actor, state.ideal_yaw, distance) {
        if services.read(actor).is_some() {
            new_chase_direction(services, actor, goal, distance);
        }
    }
}

#[cfg(test)]
mod q1_monster_decisions_tests {
    use super::*;
    use crate::constants::Q1_CONTENTS_SOLID as SOLID;

    fn bounds(min: f64, max: f64) -> Bounds {
        Bounds {
            min: [min, min, min],
            max: [max, max, max],
        }
    }

    #[test]
    fn angle_wrap() {
        assert!((angle_mod(0.0) - 0.0).abs() < 0.01);
        assert!((angle_mod(90.0) - 90.0).abs() < 0.01);
        assert!((angle_mod(360.0) - 0.0).abs() < 0.01);
        assert!((angle_mod(450.0) - 90.0).abs() < 0.01);
        assert!((angle_mod(-90.0) - 270.0).abs() < 0.01);
    }

    #[test]
    fn yaw_step_shortest_path() {
        assert_eq!(change_yaw_step(0.0, 90.0, 100.0), 90.0);
        assert_eq!(change_yaw_step(0.0, 90.0, 30.0), 30.0);
        // 200 degrees the long way wraps to -160.
        assert_eq!(change_yaw_step(0.0, 200.0, 1000.0), -160.0);
        assert_eq!(change_yaw_step(10.0, 10.0, 5.0), 0.0);
        let target = change_yaw_target(0.0, 90.0, 30.0);
        assert!((target - 30.0).abs() < 0.01);
    }

    #[test]
    fn close_enough_box() {
        assert!(close_enough(&bounds(0.0, 10.0), &bounds(20.0, 30.0), 15.0));
        assert!(!close_enough(&bounds(0.0, 10.0), &bounds(100.0, 110.0), 15.0));
        assert!(close_enough(&bounds(0.0, 10.0), &bounds(10.0, 20.0), 0.0));
    }

    #[test]
    fn swim_and_gates() {
        assert_eq!(swim_z_offset(50.0), -8.0);
        assert_eq!(swim_z_offset(10.0), 8.0);
        assert_eq!(swim_z_offset(35.0), 0.0);
        assert!(is_swim_bailout(Q1_CONTENTS_EMPTY));
        assert!(is_walk_gated(Q1_FLAG_ONGROUND as i32));
        assert!(is_walk_gated(Q1_FLAG_FLY as i32));
        assert!(!is_walk_gated(0));
        assert!(is_swim_or_fly(Q1_FLAG_SWIM as i32));
        assert!(!is_swim_or_fly(Q1_FLAG_ONGROUND as i32));
        assert_eq!(Q1_STEP_HEIGHT, 18.0);
    }

    struct Memory {
        states: std::collections::BTreeMap<String, MonsterState>,
        targets: std::collections::BTreeMap<String, MonsterTarget>,
        /// Trace behavior: `free` returns fraction 1; `wall` hits.
        trace: TraceMode,
        /// Point-contents answer for checkBottom.
        contents: i32,
        /// Scripted randomness queue.
        random: std::collections::VecDeque<i32>,
    }

    #[derive(Clone, Copy, PartialEq)]
    enum TraceMode {
        Free,
        Step,
        Wall,
    }

    impl MonsterServices for Memory {
        fn trace(&self, _actor: &str, start: [f64; 3], end: [f64; 3], _bounds: Option<&Bounds>) -> MonsterTrace {
            match self.trace {
                TraceMode::Free => MonsterTrace {
                    fraction: 1.0,
                    all_solid: false,
                    start_solid: false,
                    end,
                    hit: false,
                },
                TraceMode::Step => MonsterTrace {
                    fraction: 0.5,
                    all_solid: false,
                    start_solid: false,
                    end: [end[0], end[1], start[2] - 10.0],
                    hit: true,
                },
                TraceMode::Wall => MonsterTrace {
                    fraction: 0.0,
                    all_solid: true,
                    start_solid: false,
                    end: start,
                    hit: false,
                },
            }
        }

        fn point_contents(&self, _actor: &str, _point: [f64; 3]) -> i32 {
            self.contents
        }

        fn read(&self, actor: &str) -> Option<MonsterState> {
            self.states.get(actor).cloned()
        }

        fn read_target(&self, actor: &str) -> Option<MonsterTarget> {
            self.targets.get(actor).copied()
        }

        fn write(&mut self, actor: &str, state: MonsterState) {
            self.states.insert(actor.to_string(), state);
        }

        fn link(&mut self, _actor: &str, _touch: bool) {}

        fn next_integer(&mut self) -> i32 {
            self.random.pop_front().unwrap_or(0)
        }
    }

    fn monster(flags: i32) -> MonsterState {
        let mut state = MonsterState::zero(None);
        state.flags = flags;
        state.bounds = Bounds {
            min: [-16.0, -16.0, -24.0],
            max: [16.0, 16.0, 24.0],
        };
        state.absolute_bounds = state.bounds;
        state.yaw_speed = 90.0;
        state
    }

    fn memory(state: MonsterState, trace: TraceMode, contents: i32) -> Memory {
        let mut states = std::collections::BTreeMap::new();
        states.insert("m".to_string(), state);
        Memory {
            states,
            targets: std::collections::BTreeMap::new(),
            trace,
            contents,
            random: std::collections::VecDeque::new(),
        }
    }

    #[test]
    fn change_yaw_turns() {
        let mut services = memory(monster(Q1_FLAG_ONGROUND as i32), TraceMode::Free, SOLID);
        let mut state = services.read("m").unwrap();
        state.angles[1] = 0.0;
        state.ideal_yaw = 90.0;
        services.write("m", state);
        change_yaw(&mut services, "m");
        let after = services.read("m").unwrap();
        assert!((after.angles[1] - 90.0).abs() < 0.01);
        change_yaw(&mut services, "missing");
    }

    #[test]
    fn walk_step_lands() {
        let mut services = memory(monster(Q1_FLAG_ONGROUND as i32), TraceMode::Step, SOLID);
        assert!(walk_move(&mut services, "m", 0.0, 10.0));
        let after = services.read("m").unwrap();
        assert_eq!(after.origin[0], 10.0);
        // Not onground/fly/swim: gated out.
        let mut services = memory(monster(0), TraceMode::Step, SOLID);
        assert!(!walk_move(&mut services, "m", 0.0, 10.0));
        // Wall: no move.
        let mut services = memory(monster(Q1_FLAG_ONGROUND as i32), TraceMode::Wall, SOLID);
        assert!(!walk_move(&mut services, "m", 0.0, 10.0));
    }

    #[test]
    fn swim_flight() {
        // Swim/fly with a free trace lands at destination.
        let mut services = memory(monster(Q1_FLAG_FLY as i32), TraceMode::Free, Q1_CONTENTS_EMPTY);
        assert!(walk_move(&mut services, "m", 0.0, 10.0));
        assert_eq!(services.read("m").unwrap().origin, [10.0, 0.0, 0.0]);
    }

    #[test]
    fn check_bottom_corners() {
        let mut services = memory(monster(Q1_FLAG_ONGROUND as i32), TraceMode::Free, SOLID);
        assert!(check_bottom(&mut services, "m"));
        let mut services = memory(monster(Q1_FLAG_ONGROUND as i32), TraceMode::Free, Q1_CONTENTS_EMPTY);
        assert!(!check_bottom(&mut services, "m"));
    }

    #[test]
    fn step_direction_reverts_when_misaligned() {
        // angles.y far from ideal after changeyaw clamping: revert.
        let mut services = memory(monster(Q1_FLAG_ONGROUND as i32), TraceMode::Step, SOLID);
        let mut state = services.read("m").unwrap();
        state.angles[1] = 0.0;
        services.write("m", state);
        let moved = step_direction(&mut services, "m", 90.0, 10.0);
        assert!(moved);
        // yaw speed 90 reaches 90, so no revert; origin advanced.
        assert_eq!(services.read("m").unwrap().origin[1], 10.0);
    }

    #[test]
    fn chase_and_goal() {
        let mut services = memory(monster(Q1_FLAG_ONGROUND as i32), TraceMode::Step, SOLID);
        services.targets.insert(
            "goal".to_string(),
            MonsterTarget {
                origin: [100.0, 0.0, 0.0],
                absolute_bounds: Bounds {
                    min: [84.0, -16.0, -24.0],
                    max: [116.0, 16.0, 24.0],
                },
            },
        );
        new_chase_direction(&mut services, "m", "goal", 10.0);
        move_to_goal(&mut services, "m", "goal", 200.0, false);
        // Within range: no chase needed.
        move_to_goal(&mut services, "m", "goal", 500.0, false);
    }

    #[test]
    fn chase_table() {
        assert_eq!(chase_axes(20.0, 0.0), (0, -1));
        assert_eq!(chase_axes(0.0, 20.0), (-1, 90));
        assert_eq!(chase_axes(-20.0, -20.0), (180, 270));
        assert_eq!(chase_diagonal(0, 90), 45);
        assert_eq!(chase_diagonal(0, 270), 315);
        assert_eq!(chase_diagonal(180, 90), 135);
        assert_eq!(chase_diagonal(180, 270), 215);
        assert!(keep_move_on_bottom_fail(true));
        assert!(!keep_move_on_bottom_fail(false));
        assert!(is_misaligned(100.0));
        assert!(!is_misaligned(45.0));
        assert!(!is_misaligned(315.0));
    }
}

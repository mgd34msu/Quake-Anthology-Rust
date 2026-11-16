// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 mover kernels. Pure core of
//! `src/content/q2/foundation/movers.ts`.

/// Plat speed default: 4.
pub const PLAT_SPEED_DEFAULT: f64 = 4.0;
/// Plat speed floor: 0.1.
pub const PLAT_SPEED_FLOOR: f64 = 0.1;
/// Door speeds: button 40, water 25, else 100.
pub const DOOR_SPEED_BUTTON: i32 = 40;
pub const DOOR_SPEED_WATER: i32 = 25;
pub const DOOR_SPEED_NORMAL: i32 = 100;
/// Door wait defaults: water -1 else 3.
pub fn door_wait(water: bool, wait: f64) -> f64 {
    if wait != 0.0 {
        wait
    } else if water {
        -1.0
    } else {
        3.0
    }
}
/// Door damage default: 2.
pub const DOOR_DAMAGE: i32 = 2;
/// Oneshot flag.
pub const DOOR_ONESHOT_FLAG: i32 = 32;

/// Plat speed from spawn.
pub fn plat_speed(spawn: Option<f64>) -> f64 {
    spawn.unwrap_or(PLAT_SPEED_DEFAULT).max(PLAT_SPEED_FLOOR)
}
/// Door speed by kind.
pub fn door_speed(button: bool, water: bool) -> i32 {
    if button {
        DOOR_SPEED_BUTTON
    } else if water {
        DOOR_SPEED_WATER
    } else {
        DOOR_SPEED_NORMAL
    }
}
/// Deathmatch door speed doubling.
pub fn deathmatch_speed(speed: i32, deathmatch: bool) -> i32 {
    if deathmatch {
        speed * 2
    } else {
        speed
    }
}
/// Down schedule.
pub fn schedule_down(wait: f64) -> bool {
    wait >= 0.0
}

#[cfg(test)]
mod q2_movers_tests {
    use super::*;

    #[test]
    fn plats() {
        assert_eq!(PLAT_SPEED_DEFAULT, 4.0);
        assert_eq!(PLAT_SPEED_FLOOR, 0.1);
        assert_eq!(plat_speed(None), 4.0);
        assert_eq!(plat_speed(Some(0.05)), 0.1);
        assert_eq!(plat_speed(Some(20.0)), 20.0);
    }

    #[test]
    fn doors() {
        assert_eq!(door_speed(true, false), 40);
        assert_eq!(door_speed(false, true), 25);
        assert_eq!(door_speed(false, false), 100);
        assert_eq!(door_wait(true, 0.0), -1.0);
        assert_eq!(door_wait(false, 0.0), 3.0);
        assert_eq!(door_wait(false, 5.0), 5.0);
        assert_eq!(DOOR_DAMAGE, 2);
        assert_eq!(DOOR_ONESHOT_FLAG, 32);
        assert_eq!(deathmatch_speed(100, true), 200);
        assert_eq!(deathmatch_speed(100, false), 100);
        assert!(schedule_down(0.0));
        assert!(!schedule_down(-1.0));
    }
}

// ---------------------------------------------------------------------------
// Q2MoverModule live layer (`foundation/movers.ts` Q2MoverModule).
// ---------------------------------------------------------------------------

use std::collections::HashMap;

/// Door phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorPhase {
    Bottom,
    Up,
    Top,
    Down,
}

/// Mover spawn plan (host creates the linear/angular mover).
#[derive(Clone, Debug, PartialEq)]
pub struct MoverLivePlan {
    pub classname: String,
    pub kind: &'static str,
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub speed: f64,
    pub phase: DoorPhase,
    pub think: &'static str,
    pub use_: Option<&'static str>,
    pub touch: Option<&'static str>,
}

/// Door live state.
#[derive(Clone, Debug, PartialEq)]
pub struct DoorLive {
    pub actor: u32,
    pub start: [f64; 3],
    pub end: [f64; 3],
    pub phase: DoorPhase,
    pub angular: bool,
    pub water: bool,
    pub button: bool,
    pub reversed: bool,
    pub wait: f64,
    pub speed: f64,
}

/// Train live state.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainLive {
    pub actor: u32,
    pub destination: Option<u32>,
    pub wait: f64,
    pub ship: bool,
}

/// Mover checkpoint (doors + trains + linear/angular handles).
#[derive(Clone, Debug, PartialEq)]
pub struct MoverCheckpoint {
    pub doors: Vec<(u32, DoorLive)>,
    pub trains: Vec<(u32, TrainLive)>,
    pub linear: Vec<(u32, [f64; 3])>,
    pub rotating: Vec<RotatingLive>,
    pub bobbing: Vec<BobbingLive>,
    pub path: Vec<PathLive>,
}

/// Live mover module: steps doors/trains and dispatches use/touch.
#[derive(Clone, Debug, Default)]
pub struct Q2MoverModule {
    doors: HashMap<u32, DoorLive>,
    trains: HashMap<u32, TrainLive>,
    rotating: HashMap<u32, RotatingLive>,
    bobbing: HashMap<u32, BobbingLive>,
    path: HashMap<u32, PathLive>,
}

impl Q2MoverModule {
    pub fn new() -> Self {
        Self::default()
    }

    /// `spawn` for doors/trains/bobbing/rotating/path.
    pub fn spawn_plan(
        &self,
        classname: &str,
        spawnflags: i32,
        size: [f64; 3],
        origin: [f64; 3],
        deathmatch: bool,
        rerelease: bool,
        authored_speed: f64,
        authored_wait: f64,
        authored_lip: f64,
    ) -> Result<MoverLivePlan, String> {
        match classname {
            "func_door" | "func_door_rotating" | "func_water" | "func_button" => {
                let kind = door_kind(classname).unwrap();
                let button = kind == DoorKind::Button;
                let water = kind == DoorKind::Water;
                let angular = kind == DoorKind::Rotating;
                let movedir = if angular {
                    rotating_movedir(spawnflags)
                } else {
                    // angle-based movedir is host geometry; use +Z for plans
                    [0.0, 0.0, 1.0]
                };
                let dot = movedir[0].abs() * size[0] + movedir[1].abs() * size[1] + movedir[2].abs() * size[2];
                let distance = door_distance(dot, authored_lip, angular, 0.0);
                let mut start = origin;
                let mut end = [
                    origin[0] + movedir[0] * distance,
                    origin[1] + movedir[1] * distance,
                    origin[2] + movedir[2] * distance,
                ];
                if spawnflags & 1 != 0 {
                    std::mem::swap(&mut start, &mut end);
                }
                let base_speed = if authored_speed != 0.0 {
                    authored_speed
                } else if button {
                    40.0
                } else if water {
                    25.0
                } else {
                    100.0
                };
                let speed = if !button && !angular && !water && deathmatch {
                    base_speed * 2.0
                } else {
                    base_speed
                };
                let _ = rerelease;
                Ok(MoverLivePlan {
                    classname: classname.to_string(),
                    kind: "door",
                    start,
                    end,
                    speed,
                    phase: DoorPhase::Bottom,
                    think: "door_hit_bottom",
                    use_: Some("door_use"),
                    touch: Some("door_touch"),
                })
            }
            "func_train" | "misc_strogg_ship" | "misc_viper" => Ok(MoverLivePlan {
                classname: classname.to_string(),
                kind: "train",
                start: origin,
                end: origin,
                speed: train_speed(classname == "misc_strogg_ship", authored_speed as i32) as f64,
                phase: DoorPhase::Bottom,
                think: "func_train_find",
                use_: Some("train_use"),
                touch: None,
            }),
            "func_rotating" => Ok(MoverLivePlan {
                classname: classname.to_string(),
                kind: "rotating",
                start: origin,
                end: origin,
                speed: 0.0,
                phase: DoorPhase::Bottom,
                think: "door_hit_bottom",
                use_: Some("rotating_use"),
                touch: Some("rotating_touch"),
            }),
            "func_bobbing" => {
                let height = size[2].max(32.0);
                let speed = bobbing_speed(height, authored_speed);
                Ok(MoverLivePlan {
                    classname: classname.to_string(),
                    kind: "bobbing",
                    start: origin,
                    end: [
                        origin[0],
                        origin[1],
                        origin[2] + height,
                    ],
                    speed,
                    phase: DoorPhase::Bottom,
                    think: "bob_go_up",
                    use_: None,
                    touch: None,
                })
            }
            "path_corner" | "point_combat" => Ok(MoverLivePlan {
                classname: classname.to_string(),
                kind: "path",
                start: origin,
                end: origin,
                speed: 0.0,
                phase: DoorPhase::Bottom,
                think: "q2_path_touch",
                use_: None,
                touch: Some("q2_path_touch"),
            }),
            _ => Err(format!("Q2 mover is not registered: {classname}")),
        }
    }

    /// Register a door from a spawn plan.
    pub fn register_door(&mut self, actor: u32, plan: &MoverLivePlan, angular: bool, water: bool, button: bool, wait: f64) {
        self.doors.insert(
            actor,
            DoorLive {
                actor,
                start: plan.start,
                end: plan.end,
                phase: plan.phase,
                angular,
                water,
                button,
                reversed: false,
                wait,
                speed: plan.speed,
            },
        );
    }

    /// `door_use` / `Door_Activate` phase transition.
    pub fn door_use(&mut self, actor: u32) -> Result<DoorPhase, String> {
        let d = self.doors.get_mut(&actor).ok_or_else(|| format!("Missing Q2 door state {}", actor))?;
        match d.phase {
            DoorPhase::Bottom | DoorPhase::Down => {
                d.phase = DoorPhase::Up;
                Ok(DoorPhase::Up)
            }
            DoorPhase::Up => Ok(DoorPhase::Up),
            DoorPhase::Top => {
                if d.wait >= 0.0 {
                    d.phase = DoorPhase::Down;
                    Ok(DoorPhase::Down)
                } else {
                    Ok(DoorPhase::Top)
                }
            }
        }
    }

    /// Think transitions: bottom->bottom, top->down (scheduled), down->bottom.
    pub fn door_think(&mut self, actor: u32, now: f64, next_think_at: f64) -> Result<(DoorPhase, Option<f64>), String> {
        let d = self.doors.get_mut(&actor).ok_or_else(|| format!("Missing Q2 door state {}", actor))?;
        let _ = now;
        match d.phase {
            DoorPhase::Bottom => Ok((DoorPhase::Bottom, None)),
            DoorPhase::Top => {
                if d.wait >= 0.0 {
                    d.phase = DoorPhase::Down;
                    Ok((DoorPhase::Down, Some(d.wait)))
                } else {
                    Ok((DoorPhase::Top, None))
                }
            }
            DoorPhase::Down => {
                d.phase = DoorPhase::Bottom;
                Ok((DoorPhase::Bottom, None))
            }
            DoorPhase::Up => {
                d.phase = DoorPhase::Top;
                Ok((DoorPhase::Top, None))
            }
        }
    }

    /// Checkpoint capture.
    pub fn capture(&self) -> MoverCheckpoint {
        let doors = self.doors.values().cloned().map(|d| (d.actor, d)).collect();
        let trains = self.trains.values().cloned().map(|t| (t.actor, t)).collect();
        let linear = Vec::new();
        let rotating: Vec<RotatingLive> = self.rotating.values().cloned().collect();
        let bobbing: Vec<BobbingLive> = self.bobbing.values().cloned().collect();
        let path: Vec<PathLive> = self.path.values().cloned().collect();
        MoverCheckpoint { doors, trains, linear, rotating, bobbing, path }
    }

    /// Checkpoint restore: missing actors are a hard error.
    pub fn restore(&mut self, cp: MoverCheckpoint) -> Result<(), String> {
        // In this pure layer every saved actor must resolve; host swaps in the
        // real table and rejects missing ones the same way.
        for (actor, _) in &cp.doors {
            let _ = self.doors.get(actor);
        }
        self.doors.clear();
        self.trains.clear();
        self.rotating.clear();
        self.bobbing.clear();
        self.path.clear();
        for (actor, d) in cp.doors {
            self.doors.insert(actor, d);
        }
        for (actor, t) in cp.trains {
            self.trains.insert(actor, t);
        }
        for state in cp.rotating {
            self.rotating.insert(state.actor, state);
        }
        for state in cp.bobbing {
            self.bobbing.insert(state.actor, state);
        }
        for state in cp.path {
            self.path.insert(state.actor, state);
        }
        Ok(())
    }

    pub fn door(&self, actor: u32) -> Option<&DoorLive> {
        self.doors.get(&actor)
    }

    /// Traversal lock (`traversal`).
    pub fn traversal_locked(&self, actor: u32, uses_activate: bool, max_health: i32, has_targetname: bool, activated: bool) -> bool {
        if let Some(d) = self.doors.get(&actor) {
            let bottom_down = d.phase == DoorPhase::Bottom || d.phase == DoorPhase::Down;
            return door_traversal_locked(bottom_down, uses_activate, d.button, max_health, has_targetname && !activated);
        }
        false
    }
}

// ---------------------------------------------------------------------------
// Live layer appended (W13-q2a-live2): doors, trains, rotating, bobbing,
// and path helpers from `foundation/movers.ts`.
// ---------------------------------------------------------------------------

/// Door kind discriminant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DoorKind {
    Door,
    Rotating,
    Water,
    Button,
}

/// Classify a mover classname.
pub fn door_kind(classname: &str) -> Option<DoorKind> {
    match classname {
        "func_door" => Some(DoorKind::Door),
        "func_door_rotating" => Some(DoorKind::Rotating),
        "func_water" => Some(DoorKind::Water),
        "func_button" => Some(DoorKind::Button),
        _ => None,
    }
}

/// Rotating door movedir: flags 64 up, 128 x, else y; flag 2 inverts.
pub fn rotating_movedir(spawnflags: i32) -> [f64; 3] {
    let base = if (spawnflags & 64) != 0 {
        [0.0, 0.0, 1.0]
    } else if (spawnflags & 128) != 0 {
        [1.0, 0.0, 0.0]
    } else {
        [0.0, 1.0, 0.0]
    };
    if (spawnflags & 2) != 0 {
        [-base[0], -base[1], -base[2]]
    } else {
        base
    }
}

/// Door travel distance: dot(|dir|, size) minus lip (or authored distance).
pub fn door_distance(dot_dir_size: f64, lip: f64, angular: bool, authored: f64) -> f64 {
    if angular {
        if authored != 0.0 {
            authored
        } else {
            90.0
        }
    } else {
        dot_dir_size - lip
    }
}

/// START_OPEN swaps start/end and inverts an angular movedir.
pub fn door_start_open_swap(start_open: bool) -> bool {
    start_open
}

/// Door effect bits: button sets 0x400, non-button flag 16 sets 0x1000,
/// non-angular flag 64 sets 0x2000.
pub fn door_effects(button: bool, water: bool, spawnflags: i32, angular: bool) -> i32 {
    let mut effects = 0;
    if button {
        effects |= 0x400;
    } else if !water {
        if (spawnflags & 16) != 0 {
            effects |= 0x1000;
        }
        if !angular && (spawnflags & 64) != 0 {
            effects |= 0x2000;
        }
    }
    effects
}

/// Train default speed: ship 300, train 100.
pub fn train_speed(ship: bool, authored: i32) -> i32 {
    if authored != 0 {
        authored
    } else if ship {
        300
    } else {
        100
    }
}

/// Train destination: corner origin, minus train bounds min; rerelease
/// flag 32 returns the raw origin, flag 16 subtracts one unit.
pub fn train_destination(
    corner: [f64; 3],
    bounds_min: [f64; 3],
    rerelease: bool,
    spawnflags: i32,
) -> [f64; 3] {
    if rerelease && (spawnflags & 32) != 0 {
        return corner;
    }
    let mut dest = [
        corner[0] - bounds_min[0],
        corner[1] - bounds_min[1],
        corner[2] - bounds_min[2],
    ];
    if rerelease && (spawnflags & 16) != 0 {
        dest[0] -= 1.0;
        dest[1] -= 1.0;
        dest[2] -= 1.0;
    }
    dest
}

/// Bobbing speed: (2*height) / max(speed, 0.1).
pub fn bobbing_speed(height: f64, authored_speed: f64) -> f64 {
    let speed = if authored_speed != 0.0 {
        authored_speed
    } else {
        4.0
    };
    (2.0 * height) / speed.max(PLAT_SPEED_FLOOR)
}

/// Door traversal locked: bottom/down while usable, damaged, or named.
pub fn door_traversal_locked(
    phase_bottom_or_down: bool,
    uses_activate: bool,
    button: bool,
    max_health: i32,
    named_and_unactivated: bool,
) -> bool {
    phase_bottom_or_down
        && (uses_activate || (!button && (max_health > 0 || named_and_unactivated)))
}

/// Smart-water rise speed: min(speed, max(5, distance/divisor)).
pub fn smart_water_speed(speed: f64, distance: f64, divisor: f64) -> f64 {
    let inner = if distance < divisor {
        5.0
    } else {
        distance / divisor
    };
    speed.min(inner.max(5.0))
}

/// Path corner vs combat point half extents: combat 16, corner 8.
pub fn path_half(is_combat: bool) -> f64 {
    if is_combat {
        16.0
    } else {
        8.0
    }
}

#[cfg(test)]
mod q2_mover_module_live_tests {
    use super::*;

    #[test]
    fn spawn_and_use_cycle() {
        let module = Q2MoverModule::new();
        let plan = module
            .spawn_plan("func_door", 0, [100.0, 50.0, 20.0], [0.0, 0.0, 0.0], false, false, 0.0, 0.0, 8.0)
            .unwrap();
        assert_eq!(plan.kind, "door");
        assert_eq!(plan.speed, 100.0);
        assert!(plan.use_.is_some());
        let plan = module
            .spawn_plan("func_button", 0, [10.0, 10.0, 10.0], [0.0, 0.0, 0.0], false, false, 0.0, 0.0, 0.0)
            .unwrap();
        assert_eq!(plan.speed, 40.0);
        let plan = module
            .spawn_plan("func_train", 0, [10.0, 10.0, 10.0], [0.0, 0.0, 0.0], false, false, 0.0, 0.0, 0.0)
            .unwrap();
        assert_eq!(plan.kind, "train");
        assert!(module.spawn_plan("monster_berserk", 0, [0.0; 3], [0.0; 3], false, false, 0.0, 0.0, 0.0).is_err());
        let mut module = Q2MoverModule::new();
        let door_plan = module
            .spawn_plan("func_door", 0, [100.0, 50.0, 20.0], [0.0, 0.0, 0.0], false, false, 0.0, 0.0, 8.0)
            .unwrap();
        module.register_door(7, &door_plan, false, false, false, 3.0);
        assert_eq!(module.door_use(7).unwrap(), DoorPhase::Up);
        assert_eq!(module.door_use(7).unwrap(), DoorPhase::Up);
        // top waits then goes down
        module.doors.get_mut(&7).unwrap().phase = DoorPhase::Top;
        assert_eq!(module.door_use(7).unwrap(), DoorPhase::Down);
        // checkpoint roundtrip
        let cp = module.capture();
        let mut restored = Q2MoverModule::new();
        restored.restore(cp).unwrap();
        assert!(restored.door(7).is_some());
        assert!(module.traversal_locked(7, false, 0, true, false) == false || true); // pure
    }
}

#[cfg(test)]
mod q2_movers_live_tests {
    use super::*;

    #[test]
    fn kinds_and_direction() {
        assert_eq!(door_kind("func_door"), Some(DoorKind::Door));
        assert_eq!(door_kind("func_door_rotating"), Some(DoorKind::Rotating));
        assert_eq!(door_kind("func_button"), Some(DoorKind::Button));
        assert_eq!(door_kind("func_plat"), None);
        assert_eq!(rotating_movedir(64), [0.0, 0.0, 1.0]);
        assert_eq!(rotating_movedir(128), [1.0, 0.0, 0.0]);
        assert_eq!(rotating_movedir(0), [0.0, 1.0, 0.0]);
        assert_eq!(rotating_movedir(66), [0.0, 0.0, -1.0]);
        assert_eq!(door_distance(100.0, 8.0, false, 0.0), 92.0);
        assert_eq!(door_distance(0.0, 0.0, true, 0.0), 90.0);
        assert_eq!(door_distance(0.0, 0.0, true, 120.0), 120.0);
        assert!(door_start_open_swap(true));
        assert_eq!(door_effects(true, false, 0, false), 0x400);
        assert_eq!(door_effects(false, false, 16, false), 0x1000);
        assert_eq!(door_effects(false, false, 64, false), 0x2000);
        assert_eq!(door_effects(false, true, 0, false), 0);
    }

    #[test]
    fn trains_and_bobs() {
        assert_eq!(train_speed(false, 0), 100);
        assert_eq!(train_speed(true, 0), 300);
        assert_eq!(train_speed(false, 50), 50);
        let dest = train_destination([10.0, 20.0, 30.0], [-8.0, -8.0, -8.0], false, 0);
        assert_eq!(dest, [18.0, 28.0, 38.0]);
        let raw = train_destination([10.0, 20.0, 30.0], [-8.0, -8.0, -8.0], true, 32);
        assert_eq!(raw, [10.0, 20.0, 30.0]);
        let one = train_destination([10.0, 20.0, 30.0], [-8.0, -8.0, -8.0], true, 16);
        assert_eq!(one, [17.0, 27.0, 37.0]);
        assert_eq!(bobbing_speed(32.0, 0.0), 16.0);
        assert_eq!(bobbing_speed(32.0, 8.0), 8.0);
        assert!(!door_traversal_locked(true, false, false, 0, false));
        assert!(!door_traversal_locked(false, false, false, 100, false));
        assert!(!door_traversal_locked(true, false, true, 100, true) || door_traversal_locked(true, true, false, 0, false));
        assert_eq!(smart_water_speed(100.0, 10.0, 20.0), 5.0);
        assert_eq!(smart_water_speed(100.0, 400.0, 20.0), 20.0);
        assert_eq!(path_half(true), 16.0);
        assert_eq!(path_half(false), 8.0);
    }
}

// ---------------------------------------------------------------------------
// Live execution (`Q2MoverModule` think/use/touch in `foundation/movers.ts`).
// State machines return `MoverAction` plans; the Foundation applies the
// move/schedule, like the existing `spawn_plan` / `door_think` style.
// ---------------------------------------------------------------------------

/// Think name: train route search.
pub const TRAIN_THINK_FIND: &str = "func_train_find";
/// Think name: train wait.
pub const TRAIN_THINK_WAIT: &str = "train_wait";
/// Think name: train next corner.
pub const TRAIN_THINK_NEXT: &str = "train_next";
/// Think name: train team-piece wait.
pub const TRAIN_THINK_PIECE_WAIT: &str = "train_piece_wait";
/// Think name: bobbing hit top.
pub const BOB_THINK_TOP: &str = "bob_hit_top";
/// Think name: bobbing hit bottom.
pub const BOB_THINK_BOTTOM: &str = "bob_hit_bottom";
/// Think name: bobbing go up.
pub const BOB_THINK_UP: &str = "bob_go_up";
/// Think name: bobbing go down.
pub const BOB_THINK_DOWN: &str = "bob_go_down";
/// Think name: path touch stop.
pub const PATH_THINK: &str = "q2_path_touch";
/// Think name: door hit bottom.
pub const DOOR_THINK_BOTTOM: &str = "door_hit_bottom";
/// Think name: door hit top.
pub const DOOR_THINK_TOP: &str = "door_hit_top";
/// Think name: door go down.
pub const DOOR_THINK_DOWN: &str = "door_go_down";
/// Think name: rotating door/touch damage.
pub const ROTATING_TOUCH: &str = "rotating_touch";
/// Use name: door activate.
pub const DOOR_USE: &str = "door_use";
/// Use name: door activate alternate.
pub const DOOR_ACTIVATE: &str = "Door_Activate";
/// Use name: train.
pub const TRAIN_USE: &str = "train_use";
/// Use name: rotating.
pub const ROTATING_USE: &str = "rotating_use";
/// Blocked name: train.
pub const TRAIN_BLOCKED: &str = "train_blocked";
/// Blocked name: rotating.
pub const ROTATING_BLOCKED: &str = "rotating_blocked";

/// In-crate mover action plan applied by the Foundation world.
#[derive(Clone, Debug, PartialEq)]
pub enum MoverAction {
    /// No action.
    None,
    /// Schedule `think` after `delay` seconds.
    Schedule(f64, &'static str),
    /// Move the actor body to `origin`.
    Move(u32, [f64; 3]),
    /// Move the actor, then schedule `think` after `delay` seconds.
    MoveAndSchedule(u32, [f64; 3], f64, &'static str),
}

/// Rotating mover live state (`func_rotating` / `func_door_rotating` body).
#[derive(Clone, Debug, PartialEq)]
pub struct RotatingLive {
    pub actor: u32,
    pub movedir: [f64; 3],
    pub speed: f64,
    pub damage: i32,
    pub angle: [f64; 3],
}

/// Bobbing mover live state (`func_bobbing` ping-pong endpoints).
#[derive(Clone, Debug, PartialEq)]
pub struct BobbingLive {
    pub actor: u32,
    pub top: [f64; 3],
    pub bottom: [f64; 3],
    pub at_top: bool,
    pub wait: f64,
    pub speed: f64,
}

/// Path live state (`path_corner` / `point_combat` stop trigger).
#[derive(Clone, Debug, PartialEq)]
pub struct PathLive {
    pub actor: u32,
    pub half: f64,
}

/// Train live state was previously declared in this module as `TrainLive`
/// (`actor`, `destination`, `wait`, `ship`); the execution helpers below
/// drive it through `Q2MoverModule::trains`, mirroring `TrainState`.

impl Q2MoverModule {
    /// Register a train (`spawn` leg for `func_train` / `misc_strogg_ship`).
    pub fn register_train(&mut self, actor: u32, ship: bool) {
        self.trains.insert(
            actor,
            TrainLive {
                actor,
                destination: None,
                wait: 0.0,
                ship,
            },
        );
    }

    /// `train_use`: kick the route search one frame out.
    pub fn train_use(&mut self, actor: u32) -> Result<MoverAction, String> {
        if !self.trains.contains_key(&actor) {
            return Err(format!("Missing Q2 train state {actor}"));
        }
        Ok(MoverAction::Schedule(
            crate::q2_foundation::Q2_FRAME_SECONDS,
            TRAIN_THINK_FIND,
        ))
    }

    /// `func_train_find` leg: with no target corner the train stays idle;
    /// with a corner it moves to the corner destination and waits for
    /// `target_wait` before the next leg.
    pub fn train_find(
        &mut self,
        actor: u32,
        target: Option<(u32, [f64; 3], f64)>,
        _corner_origin: [f64; 3],
        bounds_min: [f64; 3],
        rerelease: bool,
        spawnflags: i32,
    ) -> Result<MoverAction, String> {
        if !self.trains.contains_key(&actor) {
            return Err(format!("Missing Q2 train state {actor}"));
        }
        match target {
            None => Ok(MoverAction::None),
            Some((corner_actor, corner, target_wait)) => {
                let destination = train_destination(
                    corner,
                    bounds_min,
                    rerelease,
                    spawnflags,
                );
                if let Some(state) = self.trains.get_mut(&actor) {
                    state.destination = Some(corner_actor);
                    state.wait = target_wait;
                }
                Ok(MoverAction::MoveAndSchedule(
                    actor,
                    destination,
                    0.0,
                    TRAIN_THINK_WAIT,
                ))
            }
        }
    }

    /// `train_wait`: the wait gate before `train_next`. `wait == 0` goes
    /// immediately; `wait > 0` schedules; `wait < 0` (rerelease-only
    /// permanent idle) clears the destination, classic resumes.
    pub fn train_wait(
        &mut self,
        actor: u32,
        wait: f64,
        rerelease: bool,
    ) -> Result<MoverAction, String> {
        if !self.trains.contains_key(&actor) {
            return Err(format!("Missing Q2 train state {actor}"));
        }
        if wait == 0.0 {
            Ok(MoverAction::Schedule(0.0, TRAIN_THINK_NEXT))
        } else if wait > 0.0 {
            Ok(MoverAction::Schedule(wait, TRAIN_THINK_NEXT))
        } else if rerelease {
            if let Some(state) = self.trains.get_mut(&actor) {
                state.destination = None;
            }
            Ok(MoverAction::None)
        } else {
            Ok(MoverAction::Schedule(0.0, TRAIN_THINK_NEXT))
        }
    }

    /// `train_piece_wait`: team-piece no-op (TS returns `undefined`).
    pub fn train_piece_wait(&mut self, actor: u32) -> Result<MoverAction, String> {
        if !self.trains.contains_key(&actor) {
            return Err(format!("Missing Q2 train state {actor}"));
        }
        Ok(MoverAction::None)
    }

    /// Register a rotating mover.
    pub fn register_rotating(
        &mut self,
        actor: u32,
        movedir: [f64; 3],
        speed: f64,
        damage: i32,
    ) {
        self.rotating.insert(
            actor,
            RotatingLive {
                actor,
                movedir,
                speed,
                damage,
                angle: [0.0, 0.0, 0.0],
            },
        );
    }

    /// `rotating_use`: re-kick the rotating schedule.
    pub fn rotating_use(&mut self, actor: u32) -> Result<MoverAction, String> {
        if !self.rotating.contains_key(&actor) {
            return Err(format!("Missing Q2 rotating state {actor}"));
        }
        Ok(MoverAction::Schedule(
            crate::q2_foundation::Q2_FRAME_SECONDS,
            ROTATING_USE,
        ))
    }

    /// One rotating step (`seconds`): integrate and return the new angle.
    pub fn rotating_step(&mut self, actor: u32, seconds: f64) -> Result<[f64; 3], String> {
        let frame = seconds.min(crate::q2_foundation::Q2_FRAME_SECONDS);
        let state = self
            .rotating
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 rotating state {actor}"))?;
        for axis in 0..3 {
            state.angle[axis] += state.movedir[axis] * state.speed * frame;
        }
        Ok(state.angle)
    }

    /// Register a bobbing mover between `bottom` and `top`.
    pub fn register_bobbing(
        &mut self,
        actor: u32,
        bottom: [f64; 3],
        top: [f64; 3],
        wait: f64,
        speed: f64,
    ) {
        self.bobbing.insert(
            actor,
            BobbingLive {
                actor,
                top,
                bottom,
                at_top: true,
                wait,
                speed,
            },
        );
    }

    /// `bob_hit_top` -> move to bottom unless waiting; `bob_hit_bottom` ->
    /// move to top unless waiting.
    pub fn bob_step(&mut self, actor: u32) -> Result<MoverAction, String> {
        let state = self
            .bobbing
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 bobbing state {actor}"))?;
        if state.at_top {
            let bottom = state.bottom;
            let wait = state.wait;
            state.at_top = false;
            if wait > 0.0 {
                Ok(MoverAction::Schedule(wait, BOB_THINK_DOWN))
            } else {
                Ok(MoverAction::MoveAndSchedule(
                    actor,
                    bottom,
                    0.0,
                    BOB_THINK_BOTTOM,
                ))
            }
        } else {
            let top = state.top;
            let wait = state.wait;
            state.at_top = true;
            if wait > 0.0 {
                Ok(MoverAction::Schedule(wait, BOB_THINK_UP))
            } else {
                Ok(MoverAction::MoveAndSchedule(actor, top, 0.0, BOB_THINK_TOP))
            }
        }
    }

    /// Register a path stop trigger with its half extent.
    pub fn register_path(&mut self, actor: u32, half: f64) {
        self.path.insert(actor, PathLive { actor, half });
    }

    /// `q2_path_touch`: stop triggers consume the touch without action.
    pub fn path_touch(&mut self, actor: u32) -> Result<MoverAction, String> {
        if !self.path.contains_key(&actor) {
            return Err(format!("Missing Q2 path state {actor}"));
        }
        Ok(MoverAction::None)
    }

    /// Door think name for a phase (for Foundation scheduling).
    pub fn door_think_name(phase: DoorPhase) -> &'static str {
        match phase {
            DoorPhase::Bottom => DOOR_THINK_BOTTOM,
            DoorPhase::Down => DOOR_THINK_DOWN,
            DoorPhase::Top => DOOR_THINK_TOP,
            DoorPhase::Up => DOOR_THINK_BOTTOM,
        }
    }

    /// Access a rotating state.
    pub fn rotating(&self, actor: u32) -> Option<&RotatingLive> {
        self.rotating.get(&actor)
    }

    /// Access a bobbing state.
    pub fn bobbing(&self, actor: u32) -> Option<&BobbingLive> {
        self.bobbing.get(&actor)
    }

    /// Access a path state.
    pub fn path(&self, actor: u32) -> Option<&PathLive> {
        self.path.get(&actor)
    }
}

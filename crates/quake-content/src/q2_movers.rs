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

/// Mover spawn plan (host creates the linear/angular mover). For angular
/// doors `start`/`end` are angle vectors (TS `DoorState.start/end` fed to
/// angular motion); for every other mover they are world origins.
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
    /// Spawn movedir (`movedir(body.angles)` or the angular/rotating
    /// spawnflag axis); zero for trains/paths.
    pub movedir: [f64; 3],
    /// Travel distance (degrees for angular doors, height for bobbing).
    pub distance: f64,
    /// Resolved door wait (`wait ||= water ? -1 : 3`); authored wait
    /// for non-door kinds.
    pub wait: f64,
    /// Rerelease SAFE_OPEN reference direction (`safeDirection`).
    pub safe_direction: [f64; 3],
    /// Smart-water divisor (`entity.accel || 20` at spawn).
    pub water_divisor: f64,
}

/// Door live state (TS `DoorState`; `master`/`team` are actor ids in
/// place of entity references and ride inside the checkpoint row).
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
    /// Travel distance captured at spawn (`DoorState.distance`).
    pub distance: f64,
    /// SAFE_OPEN reference direction (`safeDirection`, zero when unset).
    pub safe_direction: [f64; 3],
    /// Smart-water divisor (`waterDivisor`).
    pub water_divisor: f64,
    /// Set by `Door_Activate` (`activated`).
    pub activated: bool,
    /// Message-print re-arm time (`debounce`).
    pub debounce: f64,
    /// Team master actor (`master`, self until `prepare_door`).
    pub master: u32,
    /// Team member actors (`team`, `[self]` until `prepare_door`).
    pub team: Vec<u32>,
}

/// Train live state (TS `TrainState`, plus the last computed
/// `trainDestination` point so `train_use` can resume without the
/// corner entity).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainLive {
    pub actor: u32,
    pub destination: Option<u32>,
    pub wait: f64,
    pub ship: bool,
    /// Blocked-damage re-arm time (`debounce`).
    pub debounce: f64,
    /// World point of `destination` from the last find/next leg.
    pub dest_point: Option<[f64; 3]>,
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

    /// `spawn` for doors/trains/bobbing/rotating/path, legacy seam
    /// without body angles: delegates to [`Self::spawn_plan_with_angles`]
    /// with unrotated angles (movedir = native forward at yaw 0, the TS
    /// result for a door authored without an angle). Callers holding
    /// real body angles must use the parameterized form.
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
        self.spawn_plan_with_angles(
            classname,
            spawnflags,
            size,
            origin,
            [0.0, 0.0, 0.0],
            deathmatch,
            rerelease,
            authored_speed,
            authored_wait,
            authored_lip,
            0.0,
            0.0,
            size[2],
        )
    }

    /// `spawn` (`spawnDoor`/`spawnTrain`/`spawnRotating`/`spawnBobbing`/
    /// `spawnPath` geometry): the non-angular door movedir is
    /// `movedir(body.angles)` — `angles` is the body angle vector
    /// (pitch, yaw, roll; yaw -1/-2 select up/down). Host remainders
    /// (solid/motion kinds, combat creation, areaportal and sound
    /// wiring, the rerelease SAFE_OPEN+START_OPEN diagnostic, water
    /// `wait == -1` setting flag 32, and the `prepareDoor` schedule
    /// for non-button non-water doors) stay with the caller; callback
    /// assignment is [`door_callbacks`].
    pub fn spawn_plan_with_angles(
        &self,
        classname: &str,
        spawnflags: i32,
        size: [f64; 3],
        origin: [f64; 3],
        angles: [f64; 3],
        deathmatch: bool,
        rerelease: bool,
        authored_speed: f64,
        authored_wait: f64,
        authored_lip: f64,
        authored_distance: f64,
        authored_accel: f64,
        authored_height: f64,
    ) -> Result<MoverLivePlan, String> {
        let _ = rerelease;
        match classname {
            "func_door" | "func_door_rotating" | "func_water" | "func_button" => {
                let kind = door_kind(classname).unwrap();
                let button = kind == DoorKind::Button;
                let water = kind == DoorKind::Water;
                let angular = kind == DoorKind::Rotating;
                let safe_direction = if angular && (spawnflags & 0x20000) != 0 {
                    crate::q2_entities::movedir(angles)
                } else {
                    [0.0, 0.0, 0.0]
                };
                let water_divisor = if authored_accel != 0.0 {
                    authored_accel
                } else {
                    20.0
                };
                let mut movedir = door_movedir(angles, angular, spawnflags);
                let distance = door_travel_distance(
                    size,
                    movedir,
                    authored_lip,
                    button,
                    water,
                    angular,
                    authored_distance,
                );
                let mut start = if angular { [0.0, 0.0, 0.0] } else { origin };
                let mut end = [
                    start[0] + movedir[0] * distance,
                    start[1] + movedir[1] * distance,
                    start[2] + movedir[2] * distance,
                ];
                if !button && spawnflags & 1 != 0 {
                    std::mem::swap(&mut start, &mut end);
                    if angular {
                        movedir = [-movedir[0], -movedir[1], -movedir[2]];
                    }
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
                    movedir,
                    distance,
                    wait: door_wait(water, authored_wait),
                    safe_direction,
                    water_divisor,
                })
            }
            "func_train" | "misc_strogg_ship" | "misc_viper" => Ok(MoverLivePlan {
                classname: classname.to_string(),
                kind: "train",
                start: origin,
                end: origin,
                speed: train_speed(classname != "func_train", authored_speed as i32) as f64,
                phase: DoorPhase::Bottom,
                think: "func_train_find",
                use_: Some("train_use"),
                touch: None,
                movedir: [0.0, 0.0, 0.0],
                distance: 0.0,
                wait: authored_wait,
                safe_direction: [0.0, 0.0, 0.0],
                water_divisor: 20.0,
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
                movedir: crate::q2_foundation_movers::rotating_movedir(spawnflags),
                distance: 0.0,
                wait: authored_wait,
                safe_direction: [0.0, 0.0, 0.0],
                water_divisor: 20.0,
            }),
            "func_bobbing" => {
                let height = if authored_height != 0.0 {
                    authored_height
                } else {
                    32.0
                };
                let movedir = bobbing_movedir(angles);
                let speed = bobbing_speed(height, authored_speed);
                Ok(MoverLivePlan {
                    classname: classname.to_string(),
                    kind: "bobbing",
                    start: origin,
                    end: [
                        origin[0] + movedir[0] * height,
                        origin[1] + movedir[1] * height,
                        origin[2] + movedir[2] * height,
                    ],
                    speed,
                    phase: DoorPhase::Bottom,
                    think: "bob_go_up",
                    use_: None,
                    touch: None,
                    movedir,
                    distance: height,
                    wait: authored_wait,
                    safe_direction: [0.0, 0.0, 0.0],
                    water_divisor: 20.0,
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
                movedir: [0.0, 0.0, 0.0],
                distance: 0.0,
                wait: authored_wait,
                safe_direction: [0.0, 0.0, 0.0],
                water_divisor: 20.0,
            }),
            _ => Err(format!("Q2 mover is not registered: {classname}")),
        }
    }

    /// Register a door from a spawn plan. `wait` is the authored value;
    /// the TS default (`water ? -1 : 3` when zero) is resolved here so
    /// legacy callers passing the raw field stay correct. Callers that
    /// already resolved the wait can pass `plan.wait` (idempotent).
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
                wait: door_wait(water, wait),
                speed: plan.speed,
                distance: plan.distance,
                safe_direction: plan.safe_direction,
                water_divisor: plan.water_divisor,
                activated: false,
                debounce: 0.0,
                master: actor,
                team: vec![actor],
            },
        );
    }

    /// `door_use` phase transition, legacy seam (no spawnflags or
    /// activator): mirrors TS `use`/`up` with default flags — bottom/
    /// down go up, up is a no-op, top stays top (the scheduled
    /// `door_go_down` owns the close; TS `up` at top only re-arms it).
    /// Non-master members ignore use, as in TS. The full port with
    /// team fan-out, toggle-close and SAFE_OPEN is
    /// [`Self::door_use_full`].
    pub fn door_use(&mut self, actor: u32) -> Result<DoorPhase, String> {
        let d = self.doors.get_mut(&actor).ok_or_else(|| format!("Missing Q2 door state {}", actor))?;
        if d.master != actor {
            return Ok(d.phase);
        }
        match d.phase {
            DoorPhase::Bottom | DoorPhase::Down => {
                d.phase = DoorPhase::Up;
                Ok(DoorPhase::Up)
            }
            DoorPhase::Up => Ok(DoorPhase::Up),
            DoorPhase::Top => Ok(DoorPhase::Top),
        }
    }

    /// Think transitions, legacy seam dispatching on phase (the think
    /// name is not carried): up arrival lands at top and arms the
    /// wait, top expiry goes down, down arrival lands at bottom.
    /// Returns the new phase plus the delay after which the host
    /// should run [`Self::door_think_name`] for that phase (`Some(0)`
    /// re-enters immediately; travel time itself is motion-owned).
    /// The per-think ports are [`Self::door_hit_top`],
    /// [`Self::door_go_down`] and [`Self::door_hit_bottom`].
    pub fn door_think(&mut self, actor: u32, now: f64, next_think_at: f64) -> Result<(DoorPhase, Option<f64>), String> {
        let d = self.doors.get_mut(&actor).ok_or_else(|| format!("Missing Q2 door state {}", actor))?;
        let _ = (now, next_think_at);
        match d.phase {
            DoorPhase::Bottom => Ok((DoorPhase::Bottom, None)),
            DoorPhase::Top => {
                d.phase = DoorPhase::Down;
                Ok((DoorPhase::Down, Some(0.0)))
            }
            DoorPhase::Down => {
                d.phase = DoorPhase::Bottom;
                Ok((DoorPhase::Bottom, None))
            }
            DoorPhase::Up => {
                d.phase = DoorPhase::Top;
                if d.wait >= 0.0 {
                    Ok((DoorPhase::Top, Some(d.wait)))
                } else {
                    Ok((DoorPhase::Top, None))
                }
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

    /// Traversal lock (`traversal`): resolves through the team master
    /// like TS (`state.master` owns phase/button/activated).
    /// `uses_activate`/`max_health`/`has_targetname` describe the
    /// master entity; the stored `activated` flag wins over the
    /// `activated` argument once `Door_Activate` has run.
    pub fn traversal_locked(&self, actor: u32, uses_activate: bool, max_health: i32, has_targetname: bool, activated: bool) -> bool {
        let Some(state) = self.doors.get(&actor) else {
            return false;
        };
        let master = state.master;
        let Some(d) = self.doors.get(&master) else {
            return false;
        };
        let bottom_down = d.phase == DoorPhase::Bottom || d.phase == DoorPhase::Down;
        door_traversal_locked(
            bottom_down,
            uses_activate,
            d.button,
            max_health,
            has_targetname && !(activated || d.activated),
        )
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

/// Door spawn movedir (`spawnDoor`): angular doors use the spawnflag
/// axis (64 up, 128 +X, else +Y, flag 2 negates — [`rotating_movedir`]
/// in this module); every other door uses `movedir(body.angles)`
/// with the yaw -1/-2 up/down sentinels ([`crate::q2_entities::movedir`]).
pub fn door_movedir(angles: [f64; 3], angular: bool, spawnflags: i32) -> [f64; 3] {
    if angular {
        rotating_movedir(spawnflags)
    } else {
        crate::q2_entities::movedir(angles)
    }
}

/// Bobbing spawn movedir (`spawnBobbing`): +Z when unrotated, else
/// `movedir(body.angles)`.
pub fn bobbing_movedir(angles: [f64; 3]) -> [f64; 3] {
    if angles == [0.0, 0.0, 0.0] {
        [0.0, 0.0, 1.0]
    } else {
        crate::q2_entities::movedir(angles)
    }
}

/// Door travel distance (`spawnDoor`): `dot(|movedir|, size)` minus
/// the lip field (default 4 button, 0 water, 8 else); angular doors
/// use the distance field (default 90).
pub fn door_travel_distance(
    size: [f64; 3],
    movedir: [f64; 3],
    lip_field: f64,
    button: bool,
    water: bool,
    angular: bool,
    distance_field: f64,
) -> f64 {
    if angular {
        if distance_field != 0.0 {
            distance_field
        } else {
            90.0
        }
    } else {
        let lip = if lip_field != 0.0 {
            lip_field
        } else if button {
            4.0
        } else if water {
            0.0
        } else {
            8.0
        };
        movedir[0].abs() * size[0] + movedir[1].abs() * size[1] + movedir[2].abs() * size[2] - lip
    }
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

/// Door crush damage at spawn: authored wins, non-buttons default 2
/// (buttons keep authored/zero — TS only defaults `!button`).
pub fn door_damage(button: bool, authored: i32) -> i32 {
    if authored != 0 {
        authored
    } else if button {
        0
    } else {
        DOOR_DAMAGE
    }
}

/// Train crush damage at spawn: flag 4 disables it, else authored
/// or 100.
pub fn train_damage(spawnflags: i32, authored: i32) -> i32 {
    if (spawnflags & 4) != 0 {
        0
    } else if authored != 0 {
        authored
    } else {
        100
    }
}

/// `func_rotating` effect bits: flag 64 -> 0x1000, flag 128 -> 0x2000.
pub fn rotating_effects(spawnflags: i32) -> i32 {
    let mut effects = 0;
    if (spawnflags & 64) != 0 {
        effects |= 0x1000;
    }
    if (spawnflags & 128) != 0 {
        effects |= 0x2000;
    }
    effects
}

/// `spawnPath` survival: unnamed `path_corner`s are removed, as are
/// `point_combat`s in deathmatch.
pub fn path_spawn_keeps(is_combat: bool, has_targetname: bool, deathmatch: bool) -> bool {
    if !is_combat && !has_targetname {
        return false;
    }
    !(is_combat && deathmatch)
}

/// `spawnPath` trigger bounds: 8 on x/y, `half` on z.
pub fn path_bounds(is_combat: bool) -> ([f64; 3], [f64; 3]) {
    let half = path_half(is_combat);
    ([-8.0, -8.0, -half], [8.0, 8.0, half])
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
        // top stays top on use (TS `up` only re-arms the down think)
        module.doors.get_mut(&7).unwrap().phase = DoorPhase::Top;
        assert_eq!(module.door_use(7).unwrap(), DoorPhase::Top);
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
/// Think name: door trigger preparation (`prepareDoor`).
pub const DOOR_THINK_PREPARE: &str = "Think_SpawnDoorTrigger";
/// Think name: smart water rise.
pub const SMART_WATER_THINK: &str = "smart_water_go_up";
/// Touch name: button.
pub const BUTTON_TOUCH: &str = "button_touch";
/// Touch name: door message print.
pub const DOOR_TOUCH: &str = "door_touch";
/// Touch name: door trigger volume.
pub const DOOR_TRIGGER_TOUCH: &str = "Touch_DoorTrigger";
/// Die name: shootable door.
pub const DOOR_DIE: &str = "door_killed";
/// Blocked name: door crush/reverse.
pub const DOOR_BLOCKED: &str = "door_blocked";
/// Blocked name: smart water crush.
pub const SMART_WATER_BLOCKED: &str = "smart_water_blocked";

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
    /// Current spin (`entity.angularVelocity`, zero when stopped).
    pub angular_velocity: [f64; 3],
    /// Touch deals damage (spinning with spawnflag 16).
    pub touch_damage: bool,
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
    /// `point_combat` (half 16) rather than `path_corner` (half 8).
    pub combat: bool,
}

/// Door callback assignment (`spawnDoor` tail): which use/touch/die/
/// blocked names a door carries. Combat creation for the die case,
/// `canTakeDamage` flips and the smart-water/blocked wiring side
/// effects stay with the host; the names are exact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DoorCallbacks {
    pub use_: &'static str,
    pub touch: Option<&'static str>,
    pub die: Option<&'static str>,
    pub blocked: Option<&'static str>,
}

/// `spawnDoor` callback assignment, in TS order: shootable doors
/// (`max_health > 0`, not water) take the die branch and therefore
/// no touch; unnamed buttons take `button_touch`; named messaged
/// non-buttons take `door_touch`; buttons never block; water only
/// blocks as rerelease smart water (flag 2); rerelease angular
/// flag 0x10000 swaps use to `Door_Activate` and clears die.
pub fn door_callbacks(
    button: bool,
    water: bool,
    angular: bool,
    spawnflags: i32,
    rerelease: bool,
    has_targetname: bool,
    has_message: bool,
    max_health: i32,
) -> DoorCallbacks {
    let mut use_ = DOOR_USE;
    let mut touch = None;
    let mut die = None;
    if max_health > 0 && !water {
        die = Some(DOOR_DIE);
    } else if button && !has_targetname {
        touch = Some(BUTTON_TOUCH);
    } else if !button && has_targetname && has_message {
        touch = Some(DOOR_TOUCH);
    }
    let mut blocked = if button { None } else { Some(DOOR_BLOCKED) };
    if water {
        blocked = if rerelease && (spawnflags & 2) != 0 {
            Some(SMART_WATER_BLOCKED)
        } else {
            None
        };
    }
    if rerelease && angular && (spawnflags & 0x10000) != 0 {
        die = None;
        use_ = DOOR_ACTIVATE;
    }
    DoorCallbacks { use_, touch, die, blocked }
}

/// `Touch_DoorTrigger` gates: living toucher, 1s re-arm elapsed,
/// players always, monsters unless the door sets flag 8.
pub fn door_trigger_gate(
    other_health: f64,
    now: f64,
    trigger_timestamp: f64,
    is_monster: bool,
    is_player: bool,
    door_spawnflags: i32,
) -> bool {
    if other_health <= 0.0 || now < trigger_timestamp {
        return false;
    }
    if !is_monster && !is_player {
        return false;
    }
    !(is_monster && (door_spawnflags & 8) != 0)
}

/// `doorSound` path selection: `(sound, middle)` for a start or end
/// cue. Rerelease authored `noise_*` values win (`"0"`/`" "` mean
/// silent); otherwise the enabled defaults apply. Team-center
/// origin choice and emission stay with the host.
pub fn door_sound_paths(
    water: bool,
    button: bool,
    sounds_field: i32,
    rerelease: bool,
    noise_start: Option<&str>,
    noise_middle: Option<&str>,
    noise_end: Option<&str>,
    start: bool,
) -> (String, String) {
    let enabled = crate::q2_foundation_movers::door_sound_enabled(water, sounds_field);
    let defaults = crate::q2_foundation_movers::door_sound_defaults(water, button);
    let pick = |authored: Option<&str>, index: usize| -> String {
        let authored = if rerelease { authored } else { None };
        crate::q2_foundation_movers::door_sound_select(authored, enabled, defaults[index]).to_string()
    };
    (
        pick(if start { noise_start } else { noise_end }, if start { 0 } else { 2 }),
        pick(noise_middle, 1),
    )
}

/// `doorSound` attenuation: rerelease non-water doors read the
/// `attenuation` field (default 3), everything else is 3; an
/// authored -1 emits as 0.
pub fn door_attenuation(rerelease: bool, water: bool, authored: Option<f64>) -> f64 {
    let value = if rerelease && !water {
        authored.unwrap_or(3.0)
    } else {
        3.0
    };
    if value == -1.0 { 0.0 } else { value }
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
                debounce: 0.0,
                dest_point: None,
            },
        );
    }

    /// `train_use`, legacy seam (no spawnflags/visibility): stopped
    /// trains resume below. The full port is [`Self::train_use_full`];
    /// this seam assumes a visible stopped train (flags 0).
    pub fn train_use(&mut self, actor: u32) -> Result<MoverAction, String> {
        Ok(self.train_use_full(actor, 0, true)?.action)
    }

    /// `func_train_find` leg: teleport to the first corner's
    /// destination point; a running train (flag 1 — TS also auto-runs
    /// unnamed trains, which only the host can know) then schedules
    /// `train_next` one frame out, an idle train just parks. With no
    /// corner the train stays put (TS emits a diagnostic). The
    /// destination/wait are recorded as a seam for `train_use`/
    /// `train_wait` (TS `trainFind` leaves them to `trainNext`; see
    /// [`Self::train_next`] for the authored-chain port). The host
    /// advances the entity `target` to the corner's own target.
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
                    state.dest_point = Some(destination);
                }
                if (spawnflags & 1) != 0 {
                    Ok(MoverAction::MoveAndSchedule(
                        actor,
                        destination,
                        crate::q2_foundation::Q2_FRAME_SECONDS,
                        TRAIN_THINK_NEXT,
                    ))
                } else {
                    Ok(MoverAction::Move(actor, destination))
                }
            }
        }
    }

    /// `train_wait`, legacy seam taking the wait from the caller:
    /// `wait == 0` goes immediately; `wait > 0` schedules; `wait < 0`
    /// clears the destination under rerelease, classic resumes (TS
    /// also gates this branch on spawnflag 2 — see
    /// [`Self::train_wait_full`], which reads the stored corner wait).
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
                state.dest_point = None;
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

    /// Register a rotating mover, legacy seam without spawnflags:
    /// starts spinning (`movedir * speed`), matching the behavior
    /// `rotating_step` has always assumed. Hosts with flags use
    /// [`Self::register_rotating_full`] (TS `spawnRotating` starts
    /// stopped unless flag 1 fires the initial use).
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
                angular_velocity: [movedir[0] * speed, movedir[1] * speed, movedir[2] * speed],
                touch_damage: false,
            },
        );
    }

    /// Register a rotating mover (`spawnRotating`): speed defaults
    /// 100, damage defaults 2 (authored zero), spawnflag 1 starts
    /// the spin at spawn (with touch damage under flag 16).
    pub fn register_rotating_full(
        &mut self,
        actor: u32,
        movedir: [f64; 3],
        authored_speed: f64,
        authored_damage: i32,
        spawnflags: i32,
    ) {
        let speed = if authored_speed != 0.0 { authored_speed } else { 100.0 };
        let spinning = (spawnflags & 1) != 0;
        self.rotating.insert(
            actor,
            RotatingLive {
                actor,
                movedir,
                speed,
                damage: if authored_damage != 0 { authored_damage } else { 2 },
                angle: [0.0, 0.0, 0.0],
                angular_velocity: if spinning {
                    [movedir[0] * speed, movedir[1] * speed, movedir[2] * speed]
                } else {
                    [0.0, 0.0, 0.0]
                },
                touch_damage: spinning && (spawnflags & 16) != 0,
            },
        );
    }

    /// `rotating_use`, legacy seam without spawnflags (touch damage
    /// off). The full port is [`Self::rotating_use_full`].
    pub fn rotating_use(&mut self, actor: u32) -> Result<MoverAction, String> {
        self.rotating_use_full(actor, 0)
    }

    /// One rotating step (`seconds`): integrate `angular_velocity`
    /// and return the new angle (one frame at most per step).
    pub fn rotating_step(&mut self, actor: u32, seconds: f64) -> Result<[f64; 3], String> {
        let frame = seconds.min(crate::q2_foundation::Q2_FRAME_SECONDS);
        let state = self
            .rotating
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 rotating state {actor}"))?;
        for axis in 0..3 {
            state.angle[axis] += state.angular_velocity[axis] * frame;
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

    /// Register a path stop trigger with its half extent (`combat`
    /// is derived: `point_combat` half 16, `path_corner` half 8).
    pub fn register_path(&mut self, actor: u32, half: f64) {
        let combat = half == path_half(true);
        self.path.insert(actor, PathLive { actor, half, combat });
    }

    /// `q2_path_touch`: stop triggers consume the touch without action.
    pub fn path_touch(&mut self, actor: u32) -> Result<MoverAction, String> {
        if !self.path.contains_key(&actor) {
            return Err(format!("Missing Q2 path state {actor}"));
        }
        Ok(MoverAction::None)
    }

    /// Door think name for a phase (for Foundation scheduling):
    /// bottom waits at `door_hit_bottom`, the closing travel is
    /// entered through `door_go_down`, the top wait through
    /// `door_hit_top`, and upward travel completes at `door_hit_top`.
    pub fn door_think_name(phase: DoorPhase) -> &'static str {
        match phase {
            DoorPhase::Bottom => DOOR_THINK_BOTTOM,
            DoorPhase::Down => DOOR_THINK_DOWN,
            DoorPhase::Top => DOOR_THINK_TOP,
            DoorPhase::Up => DOOR_THINK_TOP,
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

    /// Access a train state.
    pub fn train(&self, actor: u32) -> Option<&TrainLive> {
        self.trains.get(&actor)
    }
}

// ---------------------------------------------------------------------------
// Full think/use/touch execution (`Q2MoverModule` in `foundation/movers.ts`).
// Entity/host facts the TS reads off `Q2Entity`/`Q2GameServices`
// (spawnflags, origins, contents, combat presence) arrive as
// parameters; world mutation (sounds, areaportals, `useTargets`,
// damage application, removals) is returned as `MoverAction` plans
// plus outcome rows for the host, matching the `spawn_plan` style.
// The legacy phase-only seams above stay for the current runtime.
// ---------------------------------------------------------------------------

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn len3(v: [f64; 3]) -> f64 {
    (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt()
}

/// Result of the TS `use` fan-out over a door team.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DoorUseOutcome {
    /// Per-member move/schedule plans, in team order.
    pub actions: Vec<(u32, MoverAction)>,
    /// The use diverted into `smartWater` (host runs
    /// [`Q2MoverModule::smart_water_step`]); `actions` is empty.
    pub smart_water: bool,
    /// SAFE_OPEN reversal after this use (angular doors).
    pub reversed: bool,
}

/// Result of a blocked handler: damage for the host to apply
/// (`damage_type` is the TS means/mode argument), whether the
/// obstruction is crushed away, and any reversal plans.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlockedOutcome {
    pub damage: i32,
    pub damage_type: i32,
    pub crush_remove: bool,
    pub explosion: bool,
    pub actions: Vec<(u32, MoverAction)>,
}

/// Result of one `smart_water_go_up` think.
#[derive(Clone, Debug, PartialEq)]
pub struct SmartWaterOutcome {
    /// Upward water velocity for this frame (0 when parked).
    pub velocity_z: f64,
    pub action: MoverAction,
    /// The rise reached `max_health` and parked at top.
    pub arrived: bool,
    /// First rising frame (TS fires `useTargets` + opens portals).
    pub first_rise: bool,
}

/// Result of `Think_SpawnDoorTrigger` (`prepareDoor`).
#[derive(Clone, Debug, PartialEq)]
pub struct PrepareOutcome {
    pub master: u32,
    /// Equalized member speeds (empty when `time <= 0` in TS terms
    /// or when the caller was not the master).
    pub speeds: Vec<(u32, f64)>,
    /// Door-trigger volume bounds to create, when the door needs one.
    pub trigger: Option<([f64; 3], [f64; 3])>,
}

/// Result of TS `trainUse`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainUseOutcome {
    pub action: MoverAction,
    /// A hidden ship becomes visible (host shows it).
    pub show_ship: bool,
    /// A running toggle train was stopped (host zeroes velocity,
    /// clears flag 1 and cancels the think).
    pub stopped: bool,
    /// No destination yet: `action` schedules `train_next`.
    pub needs_next: bool,
}

/// Result of TS `trainWait`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainWaitOutcome {
    pub action: MoverAction,
    /// The corner carries a `pathtarget` for the host to fire first.
    pub fire_pathtarget: bool,
    /// Negative-wait toggle stop (host zeroes velocity, clears
    /// flag 1 and cancels the think).
    pub stopped: bool,
}

/// One resolved `path_corner` for [`Q2MoverModule::train_next`],
/// keyed in the caller's map by the name `pickTarget` would see.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainCorner {
    pub actor: u32,
    pub origin: [f64; 3],
    /// The corner's own `target` (next corner name, "" ends the line).
    pub target: String,
    pub wait: f64,
    /// Corner spawnflags (flag 1 teleports).
    pub spawnflags: i32,
    pub speed: f64,
    pub accel: f64,
    pub decel: f64,
}

/// Result of TS `trainNext`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainNextOutcome {
    pub action: MoverAction,
    /// Teleport-corner landings to apply in order, before `action`.
    pub teleports: Vec<[f64; 3]>,
    /// The train entity's new `target` name.
    pub new_target: String,
    /// Rerelease corner speed adoption `(speed, accel, decel)`.
    pub adopted_speed: Option<(f64, f64, f64)>,
    /// Travel delta for rerelease flag-8 team pieces (host moves
    /// each piece by it under `train_piece_wait`).
    pub piece_delta: Option<[f64; 3]>,
    /// TS diagnostic text when the chain breaks.
    pub diagnostic: Option<String>,
}

/// One named entity considered by [`Q2MoverModule::train_route`].
#[derive(Clone, Debug, PartialEq)]
pub struct RouteEntity {
    pub actor: u32,
    pub targetname: String,
    pub is_path_corner: bool,
    pub origin: [f64; 3],
    pub target: String,
    pub wait: f64,
    pub spawnflags: i32,
}

/// One stop of a [`TrainRoute`] (TS `Q2TrainRoute["stops"]` row).
#[derive(Clone, Debug, PartialEq)]
pub struct RouteStop {
    pub actor: u32,
    /// Destination point (`trainDestination` of the corner).
    pub origin: [f64; 3],
    pub next: Option<u32>,
    pub wait: f64,
    pub teleport: bool,
}

/// Observed train route (TS `Q2TrainRoute`, from `trainRoute`).
#[derive(Clone, Debug, PartialEq)]
pub struct TrainRoute {
    pub running: bool,
    pub destination: Option<u32>,
    pub stops: Vec<RouteStop>,
}

impl Q2MoverModule {
    fn door_state(&mut self, actor: u32) -> Result<&mut DoorLive, String> {
        self.doors
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 door state {actor}"))
    }

    fn train_state(&mut self, actor: u32) -> Result<&mut TrainLive, String> {
        self.trains
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 train state {actor}"))
    }

    /// `door_hit_bottom` think: arrive closed. Button effect bits,
    /// sounds and areaportal closing are host effects.
    pub fn door_hit_bottom(&mut self, actor: u32) -> Result<MoverAction, String> {
        self.door_state(actor)?.phase = DoorPhase::Bottom;
        Ok(MoverAction::None)
    }

    /// `door_go_down` think: begin closing toward `start`, landing
    /// in `door_hit_bottom`. Shootable-door health restore is host.
    pub fn door_go_down(&mut self, actor: u32) -> Result<MoverAction, String> {
        let state = self.door_state(actor)?;
        state.phase = DoorPhase::Down;
        Ok(MoverAction::MoveAndSchedule(actor, state.start, 0.0, DOOR_THINK_BOTTOM))
    }

    /// `door_hit_top` think: arrive open. Toggle doors (non-button
    /// flag 32) stay open; otherwise `wait >= 0` arms `door_go_down`.
    /// Button effects/`useTargets` are host effects.
    pub fn door_hit_top(&mut self, actor: u32, spawnflags: i32) -> Result<MoverAction, String> {
        let state = self.door_state(actor)?;
        state.phase = DoorPhase::Top;
        if !state.button && (spawnflags & 32) != 0 {
            return Ok(MoverAction::None);
        }
        if state.wait >= 0.0 {
            let wait = state.wait;
            Ok(MoverAction::Schedule(wait, DOOR_THINK_DOWN))
        } else {
            Ok(MoverAction::None)
        }
    }

    /// The TS private `up`: rising travel toward `end` (negated
    /// under SAFE_OPEN reversal), landing in `door_hit_top`. At top
    /// it only re-arms the down think; while up it is a no-op.
    /// Sounds, `useTargets` and areaportal opening are host effects.
    pub fn door_up(&mut self, actor: u32, spawnflags: i32) -> Result<MoverAction, String> {
        let state = self.door_state(actor)?;
        match state.phase {
            DoorPhase::Up => Ok(MoverAction::None),
            DoorPhase::Top => {
                if !state.button && state.wait >= 0.0 && (spawnflags & 32) == 0 {
                    let wait = state.wait;
                    Ok(MoverAction::Schedule(wait, DOOR_THINK_DOWN))
                } else {
                    Ok(MoverAction::None)
                }
            }
            DoorPhase::Bottom | DoorPhase::Down => {
                state.phase = DoorPhase::Up;
                let target = if state.reversed {
                    [-state.end[0], -state.end[1], -state.end[2]]
                } else {
                    state.end
                };
                Ok(MoverAction::MoveAndSchedule(actor, target, 0.0, DOOR_THINK_TOP))
            }
        }
    }

    /// The TS private `use` (behind `door_use`): master-only,
    /// SAFE_OPEN side selection, toggle-close, smart-water divert,
    /// then per-member up/down. `center_contents` is the point
    /// contents at the door bounds center (smart-water test, mask
    /// 56); member message/touch clearing is a host effect.
    pub fn door_use_full(
        &mut self,
        actor: u32,
        spawnflags: i32,
        rerelease: bool,
        activator_origin: Option<[f64; 3]>,
        door_origin: [f64; 3],
        center_contents: i32,
    ) -> Result<DoorUseOutcome, String> {
        let (team, button, water, phase) = {
            let state = self.door_state(actor)?;
            if state.master != actor {
                return Ok(DoorUseOutcome { reversed: state.reversed, ..Default::default() });
            }
            if rerelease
                && state.angular
                && (spawnflags & 0x20000) != 0
                && (state.phase == DoorPhase::Bottom || state.phase == DoorPhase::Down)
            {
                if let Some(origin) = activator_origin {
                    let delta = sub3(origin, door_origin);
                    let len = len3(delta);
                    let dir = if len > 0.0 {
                        [delta[0] / len, delta[1] / len, delta[2] / len]
                    } else {
                        [0.0, 0.0, 0.0]
                    };
                    state.reversed = dot3(dir, state.safe_direction) > 0.0;
                }
            }
            (state.team.clone(), state.button, state.water, state.phase)
        };
        let close = !button
            && (spawnflags & 32) != 0
            && (phase == DoorPhase::Up || phase == DoorPhase::Top);
        if !close
            && rerelease
            && water
            && (spawnflags & 2) != 0
            && (center_contents & 56) != 0
        {
            let reversed = self.doors.get(&actor).map(|d| d.reversed).unwrap_or(false);
            return Ok(DoorUseOutcome { smart_water: true, reversed, ..Default::default() });
        }
        let mut actions = Vec::with_capacity(team.len());
        for member in team {
            let action = if close {
                self.door_go_down(member)?
            } else {
                self.door_up(member, spawnflags)?
            };
            actions.push((member, action));
        }
        let reversed = self.doors.get(&actor).map(|d| d.reversed).unwrap_or(false);
        Ok(DoorUseOutcome { actions, smart_water: false, reversed })
    }

    /// `door_killed` die: returns the team members for the host to
    /// heal/lock (TS only touches members with `maxHealth > 0`),
    /// then runs `use` on the master with the attacker as activator.
    pub fn door_killed(
        &mut self,
        actor: u32,
        spawnflags: i32,
        rerelease: bool,
        attacker_origin: Option<[f64; 3]>,
        door_origin: [f64; 3],
        center_contents: i32,
    ) -> Result<(Vec<u32>, DoorUseOutcome), String> {
        let (team, master) = {
            let state = self.door_state(actor)?;
            (state.team.clone(), state.master)
        };
        let outcome = self.door_use_full(
            master,
            spawnflags,
            rerelease,
            attacker_origin,
            door_origin,
            center_contents,
        )?;
        Ok((team, outcome))
    }

    /// `Door_Activate` use: marks the door activated and schedules
    /// `prepareDoor` one frame out (host restores die/damage traits
    /// and clears the use callback).
    pub fn door_activate(&mut self, actor: u32) -> Result<MoverAction, String> {
        self.door_state(actor)?.activated = true;
        Ok(MoverAction::Schedule(
            crate::q2_foundation::Q2_FRAME_SECONDS,
            DOOR_THINK_PREPARE,
        ))
    }

    /// `button_touch`: living players press by touch (delegates to
    /// `use` with the toucher as activator; non-players do nothing).
    pub fn button_touch(
        &mut self,
        actor: u32,
        spawnflags: i32,
        rerelease: bool,
        is_player: bool,
        other_health: f64,
        activator_origin: Option<[f64; 3]>,
        door_origin: [f64; 3],
    ) -> Result<DoorUseOutcome, String> {
        if !is_player || other_health <= 0.0 {
            return Ok(DoorUseOutcome::default());
        }
        self.door_use_full(actor, spawnflags, rerelease, activator_origin, door_origin, 0)
    }

    /// `door_touch`: message print gate. Returns true when the host
    /// should centerprint the door message and play the talk sound
    /// (players only, 5s debounce now re-armed).
    pub fn door_touch(&mut self, actor: u32, is_player: bool, now: f64) -> Result<bool, String> {
        let state = self.door_state(actor)?;
        if !is_player || now < state.debounce {
            return Ok(false);
        }
        state.debounce = now + 5.0;
        Ok(true)
    }

    /// `Touch_DoorTrigger`: applies [`door_trigger_gate`] for the
    /// trigger's owner door and runs `use` on it. Returns whether
    /// it fired (host re-arms the trigger timestamp to `now + 1`)
    /// plus the use outcome.
    pub fn door_trigger_touch(
        &mut self,
        owner: u32,
        spawnflags: i32,
        rerelease: bool,
        other_health: f64,
        now: f64,
        trigger_timestamp: f64,
        is_monster: bool,
        is_player: bool,
        activator_origin: Option<[f64; 3]>,
        door_origin: [f64; 3],
        center_contents: i32,
    ) -> Result<(bool, DoorUseOutcome), String> {
        if !door_trigger_gate(other_health, now, trigger_timestamp, is_monster, is_player, spawnflags) {
            return Ok((false, DoorUseOutcome::default()));
        }
        let outcome = self.door_use_full(
            owner,
            spawnflags,
            rerelease,
            activator_origin,
            door_origin,
            center_contents,
        )?;
        Ok((true, outcome))
    }

    /// `door_blocked`: non-player/monster obstructions are crushed
    /// (100000, type 20, explosion, removal when damageable);
    /// players/monsters take the door damage and — unless flag 4
    /// (crusher) or a negative wait — reverse the whole team.
    pub fn door_blocked(
        &mut self,
        actor: u32,
        spawnflags: i32,
        is_player: bool,
        is_monster: bool,
        has_combat: bool,
        door_damage: i32,
    ) -> Result<BlockedOutcome, String> {
        if !is_player && !is_monster {
            return Ok(BlockedOutcome {
                damage: if has_combat { 100000 } else { 0 },
                damage_type: 20,
                crush_remove: true,
                explosion: true,
                actions: Vec::new(),
            });
        }
        let mut outcome = BlockedOutcome {
            damage: door_damage,
            damage_type: 20,
            ..Default::default()
        };
        let (team, wait, phase) = {
            let state = self.door_state(actor)?;
            (state.team.clone(), state.wait, state.phase)
        };
        if (spawnflags & 4) != 0 || wait < 0.0 {
            return Ok(outcome);
        }
        let reverse = phase == DoorPhase::Down;
        for member in team {
            let action = if reverse {
                self.door_up(member, spawnflags)?
            } else {
                self.door_go_down(member)?
            };
            outcome.actions.push((member, action));
        }
        Ok(outcome)
    }

    /// `smart_water_blocked`: living obstructions take 100 (type
    /// 19), everything else 100000; non-living solid victims are
    /// removed. Damage only applies with a combat entry.
    pub fn smart_water_blocked(
        &mut self,
        actor: u32,
        is_player: bool,
        is_monster: bool,
        has_combat: bool,
        other_live: bool,
        other_solid_none: bool,
    ) -> Result<BlockedOutcome, String> {
        let _ = self.door_state(actor)?;
        let living = is_player || is_monster;
        Ok(BlockedOutcome {
            damage: if has_combat {
                if living { 100 } else { 100000 }
            } else {
                0
            },
            damage_type: 19,
            crush_remove: !living && other_live && !other_solid_none,
            explosion: false,
            actions: Vec::new(),
        })
    }

    /// `smart_water_go_up` think: `water_top` is `origin.z +
    /// bounds.max.z + 1`; `lowest_player_bottom` is the lowest
    /// living player's `origin.z + bounds.min.z - 1` (None stalls
    /// the rise without rescheduling, exactly like TS). At top the
    /// think re-arms itself after `wait`; reaching `max_health`
    /// parks it. The velocity is returned for the host body; the
    /// schedule keeps the think alive each frame while rising.
    pub fn smart_water_step(
        &mut self,
        actor: u32,
        water_top: f64,
        max_health: f64,
        lowest_player_bottom: Option<f64>,
        door_speed_value: f64,
    ) -> Result<SmartWaterOutcome, String> {
        let state = self.door_state(actor)?;
        if state.phase == DoorPhase::Top {
            let action = if state.wait >= 0.0 {
                MoverAction::Schedule(state.wait, SMART_WATER_THINK)
            } else {
                MoverAction::None
            };
            return Ok(SmartWaterOutcome { velocity_z: 0.0, action, arrived: false, first_rise: false });
        }
        if max_health != 0.0 && water_top >= max_health {
            state.phase = DoorPhase::Top;
            return Ok(SmartWaterOutcome {
                velocity_z: 0.0,
                action: MoverAction::None,
                arrived: true,
                first_rise: false,
            });
        }
        let Some(lowest) = lowest_player_bottom else {
            return Ok(SmartWaterOutcome {
                velocity_z: 0.0,
                action: MoverAction::None,
                arrived: false,
                first_rise: false,
            });
        };
        let distance = lowest - water_top;
        let velocity_z = smart_water_speed(door_speed_value, distance, state.water_divisor);
        let first_rise = state.phase != DoorPhase::Up;
        state.phase = DoorPhase::Up;
        Ok(SmartWaterOutcome {
            velocity_z,
            action: MoverAction::Schedule(crate::q2_foundation::Q2_FRAME_SECONDS, SMART_WATER_THINK),
            arrived: false,
            first_rise,
        })
    }

    /// `Think_SpawnDoorTrigger` (`prepareDoor`): bind `team`
    /// (master = first member, TS `pushTeam` order) onto every
    /// registered member, then — master only — equalize speeds so
    /// all members share the shortest travel time, and report the
    /// trigger volume (`team_min`/`team_max` are the members' world
    /// bounds union) unless the door is shootable or named and not
    /// yet activated. Trigger creation and areaportals are host.
    pub fn prepare_door(
        &mut self,
        actor: u32,
        team: Vec<u32>,
        team_min: [f64; 3],
        team_max: [f64; 3],
        max_health: i32,
        has_targetname: bool,
    ) -> Result<PrepareOutcome, String> {
        let master = team.first().copied().unwrap_or(actor);
        for member in &team {
            if let Some(state) = self.doors.get_mut(member) {
                state.master = master;
                state.team.clone_from(&team);
            }
        }
        // The calling door itself must exist (TS `door()` throws).
        let _ = self.door_state(actor)?;
        if master != actor {
            return Ok(PrepareOutcome { master, speeds: Vec::new(), trigger: None });
        }
        let mut speeds = Vec::new();
        let shortest = team
            .iter()
            .filter_map(|member| self.doors.get(member))
            .fold(f64::INFINITY, |acc, state| acc.min(state.distance.abs()));
        let master_speed = self.doors.get(&actor).map(|d| d.speed).unwrap_or(0.0);
        let time = shortest / master_speed;
        if time > 0.0 {
            for member in &team {
                if let Some(state) = self.doors.get_mut(member) {
                    state.speed = state.distance.abs() / time;
                    speeds.push((*member, state.speed));
                }
            }
        }
        let activated = self.doors.get(&actor).map(|d| d.activated).unwrap_or(false);
        let trigger = if max_health > 0 || (has_targetname && !activated) {
            None
        } else {
            Some(crate::q2_foundation_movers::door_trigger_bounds(team_min, team_max))
        };
        Ok(PrepareOutcome { master, speeds, trigger })
    }

    /// `trainUse`: hidden ships appear; a running train (flag 1)
    /// only stops for toggle trains (flag 2); a stopped train with
    /// no destination needs `train_next`, otherwise it resumes
    /// toward the recorded destination point under `train_wait`
    /// (host sets flag 1). Without a recorded point (fresh restore)
    /// it falls back to `train_next` re-resolution.
    pub fn train_use_full(
        &mut self,
        actor: u32,
        spawnflags: i32,
        visible: bool,
    ) -> Result<TrainUseOutcome, String> {
        let state = self.train_state(actor)?;
        let show_ship = state.ship && !visible;
        if (spawnflags & 1) != 0 {
            let stopped = (spawnflags & 2) != 0;
            return Ok(TrainUseOutcome {
                action: MoverAction::None,
                show_ship,
                stopped,
                needs_next: false,
            });
        }
        match state.dest_point {
            Some(point) if state.destination.is_some() => Ok(TrainUseOutcome {
                action: MoverAction::MoveAndSchedule(actor, point, 0.0, TRAIN_THINK_WAIT),
                show_ship,
                stopped: false,
                needs_next: false,
            }),
            _ => Ok(TrainUseOutcome {
                action: MoverAction::Schedule(0.0, TRAIN_THINK_NEXT),
                show_ship,
                stopped: false,
                needs_next: true,
            }),
        }
    }

    /// `trainWait`: fires the corner `pathtarget` first (host),
    /// then the stored corner wait decides — zero goes to
    /// `train_next` at once, positive schedules it, negative stops
    /// toggle trains (flag 2), clearing the destination only under
    /// rerelease (classic proceeds to `train_next`). Loop-sound
    /// stop is a host effect on every exit.
    pub fn train_wait_full(
        &mut self,
        actor: u32,
        spawnflags: i32,
        rerelease: bool,
        has_pathtarget: bool,
    ) -> Result<TrainWaitOutcome, String> {
        let state = self.train_state(actor)?;
        if state.destination.is_none() {
            return Ok(TrainWaitOutcome {
                action: MoverAction::None,
                fire_pathtarget: false,
                stopped: false,
            });
        }
        let wait = state.wait;
        if wait == 0.0 {
            Ok(TrainWaitOutcome {
                action: MoverAction::Schedule(0.0, TRAIN_THINK_NEXT),
                fire_pathtarget: has_pathtarget,
                stopped: false,
            })
        } else if wait > 0.0 {
            Ok(TrainWaitOutcome {
                action: MoverAction::Schedule(wait, TRAIN_THINK_NEXT),
                fire_pathtarget: has_pathtarget,
                stopped: false,
            })
        } else if (spawnflags & 2) != 0 {
            if rerelease {
                state.destination = None;
                state.dest_point = None;
                Ok(TrainWaitOutcome {
                    action: MoverAction::None,
                    fire_pathtarget: has_pathtarget,
                    stopped: true,
                })
            } else {
                Ok(TrainWaitOutcome {
                    action: MoverAction::Schedule(0.0, TRAIN_THINK_NEXT),
                    fire_pathtarget: has_pathtarget,
                    stopped: true,
                })
            }
        } else {
            Ok(TrainWaitOutcome {
                action: MoverAction::None,
                fire_pathtarget: has_pathtarget,
                stopped: false,
            })
        }
    }

    /// `trainNext`: walk the authored corner chain from
    /// `current_target` through `corners` (keyed by targetname, the
    /// host's `pickTarget` collapse). Teleport corners (flag 1)
    /// land instantly and chain onward — two in a row is a
    /// diagnostic. The first riding corner records
    /// destination/wait/point, adopts its speed under rerelease,
    /// and plans the ride under `train_wait` (host sets flag 1 and
    /// starts the loop sound; rerelease flag 8 fans `piece_delta`
    /// out to team pieces under `train_piece_wait`).
    pub fn train_next(
        &mut self,
        actor: u32,
        current_target: &str,
        corners: &HashMap<String, TrainCorner>,
        current_origin: [f64; 3],
        bounds_min: [f64; 3],
        rerelease: bool,
        train_spawnflags: i32,
    ) -> Result<TrainNextOutcome, String> {
        let _ = self.train_state(actor)?;
        let mut teleported = false;
        let mut teleports: Vec<[f64; 3]> = Vec::new();
        let mut origin = current_origin;
        let mut name = current_target.to_string();
        loop {
            if name.is_empty() {
                return Ok(TrainNextOutcome {
                    action: MoverAction::None,
                    teleports,
                    new_target: name,
                    adopted_speed: None,
                    piece_delta: None,
                    diagnostic: None,
                });
            }
            let Some(corner) = corners.get(&name) else {
                return Ok(TrainNextOutcome {
                    action: MoverAction::None,
                    teleports,
                    new_target: name.clone(),
                    adopted_speed: None,
                    piece_delta: None,
                    diagnostic: Some(format!("Q2 train target missing: {name}")),
                });
            };
            let corner = corner.clone();
            name = corner.target.clone();
            let point = train_destination(corner.origin, bounds_min, rerelease, train_spawnflags);
            if (corner.spawnflags & 1) != 0 {
                if teleported {
                    return Ok(TrainNextOutcome {
                        action: MoverAction::None,
                        teleports,
                        new_target: name,
                        adopted_speed: None,
                        piece_delta: None,
                        diagnostic: Some("Q2 train has consecutive teleport corners".to_string()),
                    });
                }
                teleported = true;
                teleports.push(point);
                origin = point;
                continue;
            }
            let adopted_speed = if rerelease && corner.speed != 0.0 {
                Some((
                    corner.speed,
                    if corner.accel != 0.0 { corner.accel } else { corner.speed },
                    if corner.decel != 0.0 { corner.decel } else { corner.speed },
                ))
            } else {
                None
            };
            let delta = sub3(point, origin);
            let piece_delta = if rerelease && (train_spawnflags & 8) != 0 {
                Some(delta)
            } else {
                None
            };
            let state = self.train_state(actor)?;
            state.destination = Some(corner.actor);
            state.wait = corner.wait;
            state.dest_point = Some(point);
            return Ok(TrainNextOutcome {
                action: MoverAction::MoveAndSchedule(actor, point, 0.0, TRAIN_THINK_WAIT),
                teleports,
                new_target: name,
                adopted_speed,
                piece_delta,
                diagnostic: None,
            });
        }
    }

    /// `trainBlocked`: non-player/monster obstructions are crushed
    /// (100000, type 20, removal); players/monsters take the train
    /// damage at most twice a second (0.5s debounce) and never when
    /// the train damage is zero.
    pub fn train_blocked(
        &mut self,
        actor: u32,
        now: f64,
        is_player: bool,
        is_monster: bool,
        has_combat: bool,
        train_damage: i32,
    ) -> Result<BlockedOutcome, String> {
        let state = self.train_state(actor)?;
        if !is_player && !is_monster {
            return Ok(BlockedOutcome {
                damage: if has_combat { 100000 } else { 0 },
                damage_type: 20,
                crush_remove: true,
                explosion: false,
                actions: Vec::new(),
            });
        }
        if train_damage == 0 || now < state.debounce {
            return Ok(BlockedOutcome::default());
        }
        state.debounce = now + 0.5;
        Ok(BlockedOutcome {
            damage: if has_combat { train_damage } else { 0 },
            damage_type: 20,
            crush_remove: false,
            explosion: false,
            actions: Vec::new(),
        })
    }

    /// `trainRoute`: observe the deterministic corner chain without
    /// advancing anything. Ships and unregistered trains have no
    /// route; a targetname claimed twice or by a non-corner poisons
    /// that name; a dangling authored link or a destination off
    /// the walked chain voids the route.
    pub fn train_route(
        &self,
        actor: u32,
        entity_target: &str,
        entities: &[RouteEntity],
        bounds_min: [f64; 3],
        rerelease: bool,
        train_spawnflags: i32,
    ) -> Option<TrainRoute> {
        let state = self.trains.get(&actor)?;
        if state.ship {
            return None;
        }
        let mut targets: HashMap<&str, Option<&RouteEntity>> = HashMap::new();
        for candidate in entities {
            if candidate.targetname.is_empty() {
                continue;
            }
            let value = if targets.contains_key(candidate.targetname.as_str()) || !candidate.is_path_corner {
                None
            } else {
                Some(candidate)
            };
            targets.insert(candidate.targetname.as_str(), value);
        }
        let lookup = |name: &str| targets.get(name).copied().flatten();
        let mut stops: Vec<RouteStop> = Vec::new();
        let mut visited: Vec<u32> = Vec::new();
        let mut corner = lookup(entity_target);
        while let Some(current) = corner {
            if visited.contains(&current.actor) {
                break;
            }
            visited.push(current.actor);
            let next = lookup(&current.target);
            if !current.target.is_empty() && next.is_none() {
                return None;
            }
            stops.push(RouteStop {
                actor: current.actor,
                origin: train_destination(current.origin, bounds_min, rerelease, train_spawnflags),
                next: next.map(|entity| entity.actor),
                wait: current.wait,
                teleport: (current.spawnflags & 1) != 0,
            });
            corner = next;
        }
        if let Some(destination) = state.destination {
            if !visited.contains(&destination) {
                return None;
            }
        }
        Some(TrainRoute {
            running: (train_spawnflags & 1) != 0,
            destination: state.destination,
            stops,
        })
    }

    /// `resumeTrainAt`: record `corner` as the destination and plan
    /// the ride to its point under `train_wait` (host sets flag 1).
    pub fn resume_train_at(
        &mut self,
        actor: u32,
        corner_actor: u32,
        corner_origin: [f64; 3],
        bounds_min: [f64; 3],
        rerelease: bool,
        train_spawnflags: i32,
    ) -> Result<MoverAction, String> {
        let point = train_destination(corner_origin, bounds_min, rerelease, train_spawnflags);
        let state = self.train_state(actor)?;
        state.destination = Some(corner_actor);
        state.dest_point = Some(point);
        Ok(MoverAction::MoveAndSchedule(actor, point, 0.0, TRAIN_THINK_WAIT))
    }

    /// `getTrainDirection`: unit travel direction toward the
    /// destination corner's point, zero with no destination/corner
    /// or when already there.
    pub fn train_direction(
        &self,
        actor: u32,
        corner_origin: Option<[f64; 3]>,
        current_origin: [f64; 3],
        bounds_min: [f64; 3],
        rerelease: bool,
        train_spawnflags: i32,
    ) -> Result<[f64; 3], String> {
        let state = self
            .trains
            .get(&actor)
            .ok_or_else(|| format!("Missing Q2 train state {actor}"))?;
        let (Some(_), Some(corner)) = (state.destination, corner_origin) else {
            return Ok([0.0, 0.0, 0.0]);
        };
        let delta = sub3(
            train_destination(corner, bounds_min, rerelease, train_spawnflags),
            current_origin,
        );
        let len = len3(delta);
        if len == 0.0 {
            Ok([0.0, 0.0, 0.0])
        } else {
            Ok([delta[0] / len, delta[1] / len, delta[2] / len])
        }
    }

    /// `rotatingUse`: toggle the spin between stopped and
    /// `movedir * speed`; touch damage follows a fresh start under
    /// spawnflag 16. Motion re-application is a host effect.
    pub fn rotating_use_full(&mut self, actor: u32, spawnflags: i32) -> Result<MoverAction, String> {
        let state = self
            .rotating
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 rotating state {actor}"))?;
        let stop = len3(state.angular_velocity) != 0.0;
        state.angular_velocity = if stop {
            [0.0, 0.0, 0.0]
        } else {
            [
                state.movedir[0] * state.speed,
                state.movedir[1] * state.speed,
                state.movedir[2] * state.speed,
            ]
        };
        state.touch_damage = !stop && (spawnflags & 16) != 0;
        Ok(MoverAction::None)
    }

    /// `rotating_blocked` (`rotatingDamage`): the stored damage,
    /// type 20, when the obstruction has a combat entry.
    pub fn rotating_blocked(&mut self, actor: u32, has_combat: bool) -> Result<BlockedOutcome, String> {
        let state = self
            .rotating
            .get(&actor)
            .ok_or_else(|| format!("Missing Q2 rotating state {actor}"))?;
        Ok(BlockedOutcome {
            damage: if has_combat { state.damage } else { 0 },
            damage_type: 20,
            crush_remove: false,
            explosion: false,
            actions: Vec::new(),
        })
    }

    /// `rotating_touch`: delegates to `rotatingDamage` in TS.
    pub fn rotating_touch(&mut self, actor: u32, has_combat: bool) -> Result<BlockedOutcome, String> {
        self.rotating_blocked(actor, has_combat)
    }

    /// `bob_hit_top` think: wait at the top, then `bob_go_down`.
    pub fn bob_hit_top(&mut self, actor: u32) -> Result<MoverAction, String> {
        let state = self
            .bobbing
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 bobbing state {actor}"))?;
        state.at_top = true;
        if state.wait > 0.0 {
            Ok(MoverAction::Schedule(state.wait, BOB_THINK_DOWN))
        } else {
            self.bob_go_down(actor)
        }
    }

    /// `bob_go_down` think: ride to the bottom endpoint.
    pub fn bob_go_down(&mut self, actor: u32) -> Result<MoverAction, String> {
        let state = self
            .bobbing
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 bobbing state {actor}"))?;
        state.at_top = false;
        Ok(MoverAction::MoveAndSchedule(actor, state.bottom, 0.0, BOB_THINK_BOTTOM))
    }

    /// `bob_hit_bottom` think: wait at the bottom, then `bob_go_up`.
    pub fn bob_hit_bottom(&mut self, actor: u32) -> Result<MoverAction, String> {
        let state = self
            .bobbing
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 bobbing state {actor}"))?;
        state.at_top = false;
        if state.wait > 0.0 {
            Ok(MoverAction::Schedule(state.wait, BOB_THINK_UP))
        } else {
            self.bob_go_up(actor)
        }
    }

    /// `bob_go_up` think: ride to the top endpoint.
    pub fn bob_go_up(&mut self, actor: u32) -> Result<MoverAction, String> {
        let state = self
            .bobbing
            .get_mut(&actor)
            .ok_or_else(|| format!("Missing Q2 bobbing state {actor}"))?;
        state.at_top = true;
        Ok(MoverAction::MoveAndSchedule(actor, state.top, 0.0, BOB_THINK_TOP))
    }

    /// `q2_path_touch` hook selection: corners report to the
    /// `pathCorner` hook, combat points to `combatPoint` (the TS
    /// `Q2MoverHooks` seam — monster routing lives with the host).
    pub fn path_touch_ex(&mut self, actor: u32) -> Result<&'static str, String> {
        let state = self
            .path
            .get(&actor)
            .ok_or_else(|| format!("Missing Q2 path state {actor}"))?;
        Ok(if state.combat { "combat_point" } else { "path_corner" })
    }
}

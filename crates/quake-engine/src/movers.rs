// SPDX-License-Identifier: GPL-2.0-or-later
//! Unified parametric brush mover engine built directly on `physics::step_pusher`.
//!
//! Zero game-family enums or branches: linear doors (linked pairs, key doors with
//! `wait = -1` & `worldtype` sounds), `func_plat` & Rogue `func_new_plat`,
//! Q1 & Q2 `func_door_secret` (2-stage back+side slide, shoot-only), `func_button`,
//! `func_train` (`func_train_find` initial snap), `func_wall`, hinged
//! `func_door_rotating`, Hipnotic pivot `func_rotate_entity`/`func_rotate_train`/
//! `func_rotate_door`/`func_movewall`, Rogue `func_buzzsaw`, `func_water`,
//! `func_conveyor`, `func_object` (gravity drop + crush), `func_pendulum`,
//! `func_bobbing`, `func_rotating`, and Q2/Rogue `turret_breach` + `turret_base` +
//! `turret_driver` all execute through one unified mover pipeline with automatic
//! `UnifiedWorld` area-portal hooks.

use quake_core::math::{add3, angle_vectors, dot3, length3, normalize3_or_zero, scale3, sub3};

use crate::contracts::{vec3, ContentMask, EntityId, MoverSpec, PusherProfile, TraceProfile, Vec3};
use crate::physics::{step_pusher, BlockedResponse, PusherMotion, PusherRider};
use crate::spatial::UnifiedWorld;

// ---------------------------------------------------------------------------
// World Key Audio / Messages (`doors.qc:110-128, 224-253, 426-445`)
// ---------------------------------------------------------------------------

/// `worldspawn.worldtype` key style (`0 = medieval`, `1 = metal/runic`, `2 = base`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorldKeyStyle {
    #[default]
    Medieval = 0,
    MetalRunic = 1,
    Base = 2,
}

impl WorldKeyStyle {
    pub const fn from_worldtype(worldtype: i32) -> Self {
        match worldtype {
            1 => Self::MetalRunic,
            2 => Self::Base,
            _ => Self::Medieval,
        }
    }

    pub const fn locked_sound(self) -> &'static str {
        match self {
            Self::Medieval => "doors/medtry.wav",
            Self::MetalRunic => "doors/runetry.wav",
            Self::Base => "doors/basetry.wav",
        }
    }

    pub const fn unlock_sound(self) -> &'static str {
        match self {
            Self::Medieval => "doors/meduse.wav",
            Self::MetalRunic => "doors/runeuse.wav",
            Self::Base => "doors/baseuse.wav",
        }
    }

    pub const fn locked_message(self, is_gold: bool) -> &'static str {
        match (self, is_gold) {
            (Self::Medieval, false) => "You need the silver key",
            (Self::Medieval, true) => "You need the gold key",
            (Self::MetalRunic, false) => "You need the silver runekey",
            (Self::MetalRunic, true) => "You need the gold runekey",
            (Self::Base, false) => "You need the silver keycard",
            (Self::Base, true) => "You need the gold keycard",
        }
    }
}

// ---------------------------------------------------------------------------
// Mover Behavioral Variants (Pure Mechanical Capabilities — Zero GameFamily!)
// ---------------------------------------------------------------------------

/// Linear door / plat / button state machine phase.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LinearPhase {
    #[default]
    Bottom,
    MovingUp,
    Top,
    MovingDown,
}

/// Rogue `func_new_plat` sub-mode (`quakec_rogue/newplats.qc`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NewPlatMode {
    #[default]
    Standard,
    DownAndWait,
    Toggle,
    Elevator,
    Plat2,
}

/// `func_wall` trigger behavior (`misc.qc:508` vs `g_misc.c:643`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallToggleMode {
    /// Toggles `alt_frame = 1 - alt_frame` while remaining solid/visible (`Q1 func_wall_use`).
    ToggleTextureFrame,
    /// Toggles visibility & solidity (`Q2 TRIGGER_SPAWN = 1, TOGGLE = 2, START_ON = 4`).
    TogglePresence { toggleable: bool, used_once: bool },
}

/// Waypoint for `func_train` / `func_rotate_train`.
#[derive(Clone, Debug, PartialEq)]
pub struct PathCorner {
    pub name: String,
    pub origin: Vec3,
    pub next: Option<String>,
    pub pathtarget: Option<String>,
    /// Wait seconds at stop (`< 0.0` halts train until re-triggered!).
    pub wait_secs: f32,
    /// Optional speed override.
    pub speed: Option<f32>,
    /// Optional Hipnotic `path_rotate` angular velocity / target rotation.
    pub rotate_deg_per_sec: Option<Vec3>,
    /// `spawnflags & 1` (`TELEPORT`): instant snap to next stop.
    pub teleport: bool,
}

/// Secret door 2-stage progression (`doors.qc:558-778` & `g_func.c:1866-2047`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SecretDoorState {
    /// `0=closed, 1=recessing, 2=pause1(1s), 3=sliding_side, 4=open_wait, 5=slide_back, 6=pause2(1s), 7=return_flush`.
    pub stage: u8,
    pub stage_timer: f32,
    pub open_once: bool,
    pub first_left: bool,
    pub first_down: bool,
    pub shootable: bool,
    pub t_width: f32,
    pub t_length: f32,
    pub pos0: Vec3,
    pub pos1: Vec3,
    pub pos2: Vec3,
    pub message_cooldown: f32,
}

impl SecretDoorState {
    /// Pure-data constructor for Q1 `func_door_secret` (`doors.qc:558-778`).
    /// Note: untargeted Q1 secret doors ALWAYS open only when shot (unless `NO_SHOOT=8`), NEVER by walk-up!
    pub fn from_q1_spawnflags(
        origin: Vec3,
        move1_dir: Vec3,
        move2_dir: Vec3,
        t_width: f32,
        t_length: f32,
        spawnflags: u32,
        has_targetname: bool,
    ) -> Self {
        let open_once = (spawnflags & 1) != 0;
        let first_left = (spawnflags & 2) != 0;
        let first_down = (spawnflags & 4) != 0;
        let no_shoot = (spawnflags & 8) != 0;
        let yes_shoot = (spawnflags & 16) != 0;
        let shootable = yes_shoot || (!has_targetname && !no_shoot);
        let pos1 = add3(origin, scale3(move1_dir, t_width));
        let pos2 = add3(pos1, scale3(move2_dir, t_length));
        Self {
            stage: 0,
            stage_timer: 0.0,
            open_once,
            first_left,
            first_down,
            shootable,
            t_width,
            t_length,
            pos0: origin,
            pos1,
            pos2,
            message_cooldown: 0.0,
        }
    }

    /// Pure-data constructor for Q2 `func_door_secret` (`g_func.c:1866-2047`).
    /// Spawnflags: `1 = ALWAYS_SHOOT`, `2 = 1ST_LEFT`, `4 = 1ST_DOWN`.
    pub fn from_q2_spawnflags(
        origin: Vec3,
        move1_dir: Vec3,
        move2_dir: Vec3,
        t_width: f32,
        t_length: f32,
        spawnflags: u32,
        has_targetname: bool,
    ) -> Self {
        let always_shoot = (spawnflags & 1) != 0;
        let first_left = (spawnflags & 2) != 0;
        let first_down = (spawnflags & 4) != 0;
        let shootable = always_shoot || !has_targetname;
        let pos1 = add3(origin, scale3(move1_dir, t_width));
        let pos2 = add3(pos1, scale3(move2_dir, t_length));
        Self {
            stage: 0,
            stage_timer: 0.0,
            open_once: false,
            first_left,
            first_down,
            shootable,
            t_width,
            t_length,
            pos0: origin,
            pos1,
            pos2,
            message_cooldown: 0.0,
        }
    }
}

/// Mechanical behavior of a mover entity.
#[derive(Clone, Debug, PartialEq)]
pub enum MoverKind {
    LinearDoor {
        phase: LinearPhase,
        pos_closed: Vec3,
        pos_open: Vec3,
        wait_timer: f32,
        start_open: bool,
        toggle: bool,
        no_monster: bool,
        dont_link: bool,
        link_group: Option<u32>,
        required_key_mask: u32,
        key_is_gold: bool,
        consume_key_on_unlock: bool,
        world_key_style: WorldKeyStyle,
        health: i32,
        max_health: i32,
    },
    Platform {
        phase: LinearPhase,
        pos_low: Vec3,
        pos_high: Vec3,
        wait_timer: f32,
        top_relower_delay: f32,
        low_trigger: bool,
        new_plat_mode: NewPlatMode,
    },
    SecretDoor(SecretDoorState),
    Button {
        phase: LinearPhase,
        pos_rest: Vec3,
        pos_pressed: Vec3,
        wait_timer: f32,
        health: i32,
        max_health: i32,
        alt_frame: u8,
    },
    Train {
        stops: Vec<PathCorner>,
        current_stop: usize,
        active: bool,
        initialized_snap: bool,
        wait_timer: f32,
        toggle_use: bool,
        block_stops: bool,
        local_mins: Vec3,
    },
    Wall {
        mode: WallToggleMode,
        alt_frame: u8,
    },
    RotatingDoor {
        phase: LinearPhase,
        angles_closed: Vec3,
        angles_open: Vec3,
        wait_timer: f32,
        reverse: bool,
    },
    ContinuousRotator {
        active: bool,
        axis: Vec3,
        reverse: bool,
        touch_pain: bool,
    },
    /// Hipnotic `func_rotate_entity`, `func_rotate_train`, `func_rotate_door`, `func_movewall` (`hiprot.qc`).
    HipnoticPivot {
        mode: HipnoticPivotMode,
        pivot: Vec3,
        base_angles: Vec3,
        target_angles: Vec3,
        duration_secs: f32,
        progress: f32,
        opening: bool,
        active: bool,
        movewall_visible: bool,
        movewall_touch_damage: bool,
        movewall_nonblocking: bool,
        stops: Vec<PathCorner>,
        current_stop: usize,
    },
    Buzzsaw {
        axis: Vec3,
        active: bool,
        pos_a: Vec3,
        pos_b: Vec3,
        going_to_b: bool,
    },
    MovingWater {
        phase: LinearPhase,
        pos_closed: Vec3,
        pos_open: Vec3,
        wait_timer: f32,
        start_open: bool,
    },
    Conveyor {
        movedir: Vec3,
        active: bool,
        toggle: bool,
    },
    /// Q2 `func_object` (`g_misc.c:661-742`): waits supported or triggered, falls under gravity, crushes on impact!
    FallingObject {
        released: bool,
        release_delay: f32,
        gravity: f32,
        velocity: Vec3,
        landed: bool,
        trigger_spawn: bool,
    },
    Pendulum {
        axis: Vec3,
        amplitude_deg: f32,
        angular_freq: f32,
        phase_rad: f32,
        elapsed: f32,
    },
    Bobbing {
        axis: Vec3,
        height: f32,
        period_secs: f32,
        phase_frac: f32,
        base_origin: Vec3,
        elapsed: f32,
    },
    /// Q2/Rogue `turret_breach` + `turret_base` + `turret_driver` (`g_turret.c`).
    Turret {
        base_submodel: Option<usize>,
        driver_id: Option<EntityId>,
        driver_alive: bool,
        min_pitch: f32,
        max_pitch: f32,
        min_yaw: f32,
        max_yaw: f32,
        target_pos: Option<Vec3>,
        fire_cooldown: f32,
        projectile_speed: f32,
        damage: f32,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HipnoticPivotMode {
    RotateEntity,
    RotateTrain,
    RotateDoor,
    MoveWall,
}

/// Complete unified mover entity instance.
#[derive(Clone, Debug)]
pub struct MoverEntity {
    pub id: EntityId,
    pub submodel_id: usize,
    pub targetname: Option<String>,
    pub target: Option<String>,
    pub message: Option<String>,
    pub spec: MoverSpec,
    pub pusher_profile: PusherProfile,
    pub origin: Vec3,
    pub angles: Vec3,
    pub ltime: f32,
    pub visible: bool,
    pub solid: bool,
    pub kind: MoverKind,
}

/// Events emitted by the unified mover engine.
#[derive(Clone, Debug, PartialEq)]
pub enum MoverEvent {
    FireTarget {
        mover: EntityId,
        target: String,
    },
    CrushDamage {
        mover: EntityId,
        victim: EntityId,
        damage: f32,
    },
    DoorLocked {
        mover: EntityId,
        message: &'static str,
        sound: &'static str,
    },
    DoorUnlocked {
        mover: EntityId,
        consumed_key_mask: u32,
        sound: &'static str,
    },
    AreaPortalChanged {
        mover: EntityId,
        portal_id: usize,
        open: bool,
    },
    Message {
        mover: EntityId,
        text: String,
        sound: &'static str,
    },
    TurretFired {
        mover: EntityId,
        origin: Vec3,
        dir: Vec3,
        speed: f32,
        damage: f32,
    },
    ConveyorPush {
        mover: EntityId,
        rider: EntityId,
        delta: Vec3,
    },
}

/// Unified mover manager stepping all parametric movers through `physics::step_pusher`.
#[derive(Default)]
pub struct MoverSystem {
    pub movers: Vec<MoverEntity>,
}

impl MoverSystem {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, mut mover: MoverEntity, world: &mut UnifiedWorld) -> usize {
        // Key doors ALWAYS force `wait = -1.0` (stay open forever once unlocked, `doors.qc:401`).
        if let MoverKind::LinearDoor {
            required_key_mask,
            start_open,
            ..
        } = &mover.kind
        {
            if *required_key_mask != 0 {
                mover.spec.wait_secs = -1.0;
            }
            if let Some(portal_id) = mover.spec.area_portal {
                // `START_OPEN` doors start with their area portal OPEN!
                world.set_area_portal_state(portal_id, *start_open);
            }
        }
        world.set_submodel_transform(mover.submodel_id, mover.origin, mover.angles);
        world.set_submodel_solid(mover.submodel_id, mover.solid);
        let idx = self.movers.len();
        self.movers.push(mover);
        idx
    }

    pub fn mover(&self, id: EntityId) -> Option<&MoverEntity> {
        self.movers.iter().find(|m| m.id == id)
    }

    pub fn mover_mut(&mut self, id: EntityId) -> Option<&mut MoverEntity> {
        self.movers.iter_mut().find(|m| m.id == id)
    }

    /// Runs `func_train_find` (`plats.qc:269-276`): snaps every uninitialized `func_train`
    /// to `first_stop.origin - local_mins` BEFORE it begins moving!
    pub fn init_trains(&mut self, world: &mut UnifiedWorld) {
        for m in &mut self.movers {
            if let MoverKind::Train {
                stops,
                current_stop,
                initialized_snap,
                local_mins,
                ..
            } = &mut m.kind
            {
                if !*initialized_snap && !stops.is_empty() {
                    let snap = sub3(stops[0].origin, *local_mins);
                    m.origin = snap;
                    *current_stop = if stops.len() > 1 { 1 } else { 0 };
                    *initialized_snap = true;
                    world.set_submodel_transform(m.submodel_id, m.origin, m.angles);
                }
            }
        }
    }

    /// Handles a player/actor touching a mover (key doors, secret door message-only, buttons, plats).
    pub fn touch_mover(
        &mut self,
        mover_id: EntityId,
        toucher_is_monster: bool,
        toucher_keys_mask: &mut u32,
        world: &mut UnifiedWorld,
        events: &mut Vec<MoverEvent>,
    ) -> bool {
        let Some(idx) = self.movers.iter().position(|m| m.id == mover_id) else {
            return false;
        };

        let mut unlock_group: Option<u32> = None;
        let mut activated = false;

        let mover = &mut self.movers[idx];
        match &mut mover.kind {
            MoverKind::LinearDoor {
                phase,
                start_open,
                required_key_mask,
                key_is_gold,
                consume_key_on_unlock,
                world_key_style,
                no_monster,
                link_group,
                ..
            } => {
                if toucher_is_monster && (*no_monster || *required_key_mask != 0) {
                    return false;
                }
                if *required_key_mask != 0 {
                    let req = *required_key_mask;
                    if (*toucher_keys_mask & req) != req {
                        events.push(MoverEvent::DoorLocked {
                            mover: mover_id,
                            message: world_key_style.locked_message(*key_is_gold),
                            sound: world_key_style.locked_sound(),
                        });
                        return false;
                    }
                    let consumed = if *consume_key_on_unlock {
                        *toucher_keys_mask &= !req;
                        req
                    } else {
                        0
                    };
                    *required_key_mask = 0;
                    unlock_group = *link_group;
                    events.push(MoverEvent::DoorUnlocked {
                        mover: mover_id,
                        consumed_key_mask: consumed,
                        sound: world_key_style.unlock_sound(),
                    });
                }
                if *phase == LinearPhase::Bottom || *phase == LinearPhase::MovingDown {
                    *phase = LinearPhase::MovingUp;
                    // Exact `doors.qc:92` & `g_func.c:945`: `func_door` fires targets on `MovingUp` start!
                    if let Some(ref tgt) = mover.target {
                        events.push(MoverEvent::FireTarget {
                            mover: mover_id,
                            target: tgt.clone(),
                        });
                    }
                    // Normal doors open their area portal on `MovingUp`; `START_OPEN` doors stay open until `Top`!
                    if !*start_open {
                        if let Some(portal_id) = mover.spec.area_portal {
                            world.set_area_portal_state(portal_id, true);
                            events.push(MoverEvent::AreaPortalChanged {
                                mover: mover_id,
                                portal_id,
                                open: true,
                            });
                        }
                    }
                    activated = true;
                }
            }
            MoverKind::SecretDoor(secret) => {
                // CRITICAL: walking near a `func_door_secret` NEVER opens it — only prints message!
                if secret.message_cooldown <= 0.0 {
                    if let Some(ref msg) = mover.message {
                        secret.message_cooldown = 2.0;
                        events.push(MoverEvent::Message {
                            mover: mover_id,
                            text: msg.clone(),
                            sound: "misc/talk.wav",
                        });
                    }
                }
                return false;
            }
            MoverKind::Button {
                phase, max_health, ..
            } => {
                if *max_health > 0 {
                    return false; // Shoot-only button
                }
                if *phase == LinearPhase::Bottom {
                    *phase = LinearPhase::MovingUp;
                    activated = true;
                }
            }
            MoverKind::Platform {
                phase,
                wait_timer,
                top_relower_delay,
                ..
            } => {
                if *phase == LinearPhase::Bottom {
                    *phase = LinearPhase::MovingUp;
                    activated = true;
                } else if *phase == LinearPhase::Top {
                    // `plats.qc:56`: touching plat at top resets wait to `1.0s` (`top_relower_delay`).
                    *wait_timer = *top_relower_delay;
                }
            }
            MoverKind::RotatingDoor { phase, .. } if *phase == LinearPhase::Bottom => {
                *phase = LinearPhase::MovingUp;
                if let Some(portal_id) = mover.spec.area_portal {
                    world.set_area_portal_state(portal_id, true);
                    events.push(MoverEvent::AreaPortalChanged {
                        mover: mover_id,
                        portal_id,
                        open: true,
                    });
                }
                activated = true;
            }
            _ => {}
        }

        // Propagate unlock & open to linked door partners!
        if let Some(group) = unlock_group.or_else(|| match &self.movers[idx].kind {
            MoverKind::LinearDoor {
                link_group,
                dont_link,
                ..
            } if !*dont_link && activated => *link_group,
            _ => None,
        }) {
            for partner in &mut self.movers {
                if partner.id == mover_id {
                    continue;
                }
                if let MoverKind::LinearDoor {
                    phase,
                    required_key_mask,
                    link_group: Some(pg),
                    dont_link,
                    ..
                } = &mut partner.kind
                {
                    if *pg == group && !*dont_link {
                        if unlock_group.is_some() {
                            *required_key_mask = 0;
                        }
                        if activated
                            && (*phase == LinearPhase::Bottom || *phase == LinearPhase::MovingDown)
                        {
                            *phase = LinearPhase::MovingUp;
                        }
                    }
                }
            }
        }

        activated
    }

    /// Handles weapon damage hitting a shootable mover (`func_door_secret`, shootable `func_door`/`func_button`).
    pub fn damage_mover(
        &mut self,
        mover_id: EntityId,
        damage: i32,
        world: &mut UnifiedWorld,
        events: &mut Vec<MoverEvent>,
    ) -> bool {
        let Some(idx) = self.movers.iter().position(|m| m.id == mover_id) else {
            return false;
        };
        let mover = &mut self.movers[idx];
        match &mut mover.kind {
            MoverKind::SecretDoor(secret) => {
                if secret.shootable && secret.stage == 0 {
                    secret.stage = 1;
                    return true;
                }
                false
            }
            MoverKind::LinearDoor {
                phase,
                start_open,
                health,
                max_health,
                ..
            } => {
                if *max_health <= 0 {
                    return false;
                }
                *health -= damage;
                if *health <= 0 && *phase == LinearPhase::Bottom {
                    *phase = LinearPhase::MovingUp;
                    if let Some(ref tgt) = mover.target {
                        events.push(MoverEvent::FireTarget {
                            mover: mover_id,
                            target: tgt.clone(),
                        });
                    }
                    if !*start_open {
                        if let Some(portal_id) = mover.spec.area_portal {
                            world.set_area_portal_state(portal_id, true);
                            events.push(MoverEvent::AreaPortalChanged {
                                mover: mover_id,
                                portal_id,
                                open: true,
                            });
                        }
                    }
                    return true;
                }
                false
            }
            MoverKind::Button {
                phase,
                health,
                max_health,
                ..
            } => {
                if *max_health <= 0 {
                    return false;
                }
                *health -= damage;
                if *health <= 0 && *phase == LinearPhase::Bottom {
                    *phase = LinearPhase::MovingUp;
                    return true;
                }
                false
            }
            _ => false,
        }
    }

    /// Triggers all movers matching `targetname` (e.g. from a button, relay, or trigger).
    pub fn use_by_targetname(
        &mut self,
        targetname: &str,
        world: &mut UnifiedWorld,
        events: &mut Vec<MoverEvent>,
    ) -> usize {
        let mut count = 0;
        for m in &mut self.movers {
            if m.targetname.as_deref() != Some(targetname) {
                continue;
            }
            count += 1;
            match &mut m.kind {
                MoverKind::LinearDoor {
                    phase,
                    toggle,
                    start_open,
                    ..
                } => {
                    if *toggle && *phase == LinearPhase::Top {
                        *phase = LinearPhase::MovingDown;
                        // `START_OPEN` doors re-open their area portal on `MovingDown` (`g_func.cpp:1298-1342`)!
                        if *start_open {
                            if let Some(portal_id) = m.spec.area_portal {
                                world.set_area_portal_state(portal_id, true);
                                events.push(MoverEvent::AreaPortalChanged {
                                    mover: m.id,
                                    portal_id,
                                    open: true,
                                });
                            }
                        }
                    } else if *phase == LinearPhase::Bottom || *phase == LinearPhase::MovingDown {
                        *phase = LinearPhase::MovingUp;
                        if let Some(ref tgt) = m.target {
                            events.push(MoverEvent::FireTarget {
                                mover: m.id,
                                target: tgt.clone(),
                            });
                        }
                        if !*start_open {
                            if let Some(portal_id) = m.spec.area_portal {
                                world.set_area_portal_state(portal_id, true);
                                events.push(MoverEvent::AreaPortalChanged {
                                    mover: m.id,
                                    portal_id,
                                    open: true,
                                });
                            }
                        }
                    }
                }
                MoverKind::SecretDoor(secret) => {
                    if secret.stage == 0 {
                        secret.stage = 1;
                    }
                }
                MoverKind::Platform {
                    phase,
                    new_plat_mode,
                    ..
                } => match *new_plat_mode {
                    NewPlatMode::Toggle => {
                        if *phase == LinearPhase::Top {
                            *phase = LinearPhase::MovingDown;
                        } else if *phase == LinearPhase::Bottom {
                            *phase = LinearPhase::MovingUp;
                        }
                    }
                    _ => {
                        if *phase == LinearPhase::Bottom {
                            *phase = LinearPhase::MovingUp;
                        }
                    }
                },
                MoverKind::Button { phase, .. } => {
                    if *phase == LinearPhase::Bottom {
                        *phase = LinearPhase::MovingUp;
                    }
                }
                MoverKind::Train {
                    active, toggle_use, ..
                } => {
                    if *toggle_use {
                        *active = !*active;
                    } else if !*active {
                        *active = true;
                    }
                }
                MoverKind::Wall { mode, alt_frame } => match mode {
                    WallToggleMode::ToggleTextureFrame => {
                        *alt_frame = 1 - *alt_frame;
                    }
                    WallToggleMode::TogglePresence {
                        toggleable,
                        used_once,
                    } => {
                        if *toggleable || !*used_once {
                            m.visible = !m.visible;
                            m.solid = m.visible;
                            world.set_submodel_solid(m.submodel_id, m.solid);
                            *used_once = true;
                        }
                    }
                },
                MoverKind::RotatingDoor { phase, .. } => {
                    if *phase == LinearPhase::Bottom {
                        *phase = LinearPhase::MovingUp;
                    } else if *phase == LinearPhase::Top {
                        *phase = LinearPhase::MovingDown;
                    }
                }
                MoverKind::ContinuousRotator { active, .. } => {
                    *active = !*active;
                }
                MoverKind::HipnoticPivot {
                    mode,
                    opening,
                    active,
                    ..
                } => match *mode {
                    HipnoticPivotMode::RotateDoor => {
                        *opening = !*opening;
                        *active = true;
                    }
                    _ => {
                        *active = !*active;
                    }
                },
                MoverKind::Buzzsaw { active, .. } => {
                    *active = !*active;
                }
                MoverKind::MovingWater { phase, .. } => {
                    if *phase == LinearPhase::Bottom {
                        *phase = LinearPhase::MovingUp;
                    } else if *phase == LinearPhase::Top {
                        *phase = LinearPhase::MovingDown;
                    }
                }
                MoverKind::Conveyor { active, toggle, .. } => {
                    if *toggle {
                        *active = !*active;
                    } else {
                        *active = true;
                    }
                }
                MoverKind::FallingObject {
                    released,
                    trigger_spawn,
                    ..
                } => {
                    if *trigger_spawn && !m.visible {
                        m.visible = true;
                        m.solid = true;
                        world.set_submodel_solid(m.submodel_id, true);
                    }
                    *released = true;
                }
                MoverKind::Pendulum { .. }
                | MoverKind::Bobbing { .. }
                | MoverKind::Turret { .. } => {}
            }
        }
        count
    }

    /// Steps ALL movers by `dt` via transactional `physics::step_pusher`, updating
    /// `UnifiedWorld` submodels, area portals, carried riders, and emitted events.
    pub fn step(
        &mut self,
        world: &mut UnifiedWorld,
        riders: &mut [PusherRider],
        dt: f32,
    ) -> Vec<MoverEvent> {
        let mut events = Vec::new();
        if dt <= 0.0 {
            return events;
        }
        self.init_trains(world);

        for m in &mut self.movers {
            let mut lin_vel = vec3(0.0, 0.0, 0.0);
            let mut ang_vel = vec3(0.0, 0.0, 0.0);
            let mut post_reach: Option<PostReachAction> = None;

            match &mut m.kind {
                MoverKind::LinearDoor {
                    phase,
                    pos_closed,
                    pos_open,
                    wait_timer,
                    start_open,
                    toggle,
                    health,
                    max_health,
                    ..
                } => match *phase {
                    LinearPhase::MovingUp => {
                        let (v, reached) = linear_step_vel(m.origin, *pos_open, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            post_reach = Some(PostReachAction::LinearDoorTop);
                        }
                    }
                    LinearPhase::Top => {
                        if !*toggle && m.spec.wait_secs >= 0.0 {
                            *wait_timer -= dt;
                            if *wait_timer <= 0.0 {
                                *phase = LinearPhase::MovingDown;
                                // `START_OPEN` doors open their area portal when leaving `Top` (`MovingDown`)!
                                if *start_open {
                                    if let Some(portal_id) = m.spec.area_portal {
                                        world.set_area_portal_state(portal_id, true);
                                        events.push(MoverEvent::AreaPortalChanged {
                                            mover: m.id,
                                            portal_id,
                                            open: true,
                                        });
                                    }
                                }
                            }
                        }
                    }
                    LinearPhase::MovingDown => {
                        let (v, reached) = linear_step_vel(m.origin, *pos_closed, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            if *max_health > 0 {
                                *health = *max_health;
                            }
                            post_reach = Some(PostReachAction::LinearDoorBottom);
                        }
                    }
                    LinearPhase::Bottom => {}
                },
                MoverKind::Platform {
                    phase,
                    pos_low,
                    pos_high,
                    wait_timer,
                    new_plat_mode,
                    ..
                } => match *phase {
                    LinearPhase::MovingUp => {
                        let (v, reached) = linear_step_vel(m.origin, *pos_high, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            post_reach = Some(PostReachAction::PlatTop);
                        }
                    }
                    LinearPhase::Top => {
                        if *new_plat_mode != NewPlatMode::Toggle && m.spec.wait_secs >= 0.0 {
                            *wait_timer -= dt;
                            if *wait_timer <= 0.0 {
                                *phase = LinearPhase::MovingDown;
                            }
                        }
                    }
                    LinearPhase::MovingDown => {
                        let (v, reached) = linear_step_vel(m.origin, *pos_low, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            post_reach = Some(PostReachAction::PlatBottom);
                        }
                    }
                    LinearPhase::Bottom => {}
                },
                MoverKind::SecretDoor(secret) => {
                    if secret.message_cooldown > 0.0 {
                        secret.message_cooldown = (secret.message_cooldown - dt).max(0.0);
                    }
                    match secret.stage {
                        1 => {
                            let (v, reached) =
                                linear_step_vel(m.origin, secret.pos1, m.spec.speed, dt);
                            lin_vel = v;
                            if reached {
                                post_reach = Some(PostReachAction::SecretAdvance(2, 1.0));
                            }
                        }
                        2 => {
                            secret.stage_timer -= dt;
                            if secret.stage_timer <= 0.0 {
                                secret.stage = 3;
                            }
                        }
                        3 => {
                            let (v, reached) =
                                linear_step_vel(m.origin, secret.pos2, m.spec.speed, dt);
                            lin_vel = v;
                            if reached {
                                let wait = if secret.open_once || m.spec.wait_secs < 0.0 {
                                    -1.0
                                } else {
                                    m.spec.wait_secs
                                };
                                post_reach = Some(PostReachAction::SecretAdvance(4, wait));
                            }
                        }
                        4 => {
                            if !secret.open_once && m.spec.wait_secs >= 0.0 {
                                secret.stage_timer -= dt;
                                if secret.stage_timer <= 0.0 {
                                    secret.stage = 5;
                                }
                            }
                        }
                        5 => {
                            let (v, reached) =
                                linear_step_vel(m.origin, secret.pos1, m.spec.speed, dt);
                            lin_vel = v;
                            if reached {
                                post_reach = Some(PostReachAction::SecretAdvance(6, 1.0));
                            }
                        }
                        6 => {
                            secret.stage_timer -= dt;
                            if secret.stage_timer <= 0.0 {
                                secret.stage = 7;
                            }
                        }
                        7 => {
                            let (v, reached) =
                                linear_step_vel(m.origin, secret.pos0, m.spec.speed, dt);
                            lin_vel = v;
                            if reached {
                                post_reach = Some(PostReachAction::SecretAdvance(0, 0.0));
                            }
                        }
                        _ => {}
                    }
                }
                MoverKind::Button {
                    phase,
                    pos_rest,
                    pos_pressed,
                    wait_timer,
                    health,
                    max_health,
                    alt_frame,
                } => match *phase {
                    LinearPhase::MovingUp => {
                        let (v, reached) =
                            linear_step_vel(m.origin, *pos_pressed, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            *alt_frame = 1; // `+1` alternate texture frame at `STATE_TOP`
                            post_reach = Some(PostReachAction::ButtonTop);
                        }
                    }
                    LinearPhase::Top => {
                        if m.spec.wait_secs >= 0.0 {
                            *wait_timer -= dt;
                            if *wait_timer <= 0.0 {
                                *phase = LinearPhase::MovingDown;
                            }
                        }
                    }
                    LinearPhase::MovingDown => {
                        let (v, reached) = linear_step_vel(m.origin, *pos_rest, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            *alt_frame = 0;
                            if *max_health > 0 {
                                *health = *max_health;
                            }
                            post_reach = Some(PostReachAction::ButtonBottom);
                        }
                    }
                    LinearPhase::Bottom => {}
                },
                MoverKind::Train {
                    stops,
                    current_stop,
                    active,
                    wait_timer,
                    local_mins,
                    ..
                } => {
                    if *active && !stops.is_empty() {
                        if *wait_timer > 0.0 {
                            *wait_timer = (*wait_timer - dt).max(0.0);
                        } else {
                            let stop = &stops[*current_stop];
                            let dest = sub3(stop.origin, *local_mins);
                            if stop.teleport {
                                m.origin = dest;
                                world.set_submodel_transform(m.submodel_id, m.origin, m.angles);
                                post_reach = Some(PostReachAction::TrainStopReached);
                            } else {
                                let spd = stop.speed.unwrap_or(m.spec.speed);
                                let (v, reached) = linear_step_vel(m.origin, dest, spd, dt);
                                lin_vel = v;
                                if reached {
                                    post_reach = Some(PostReachAction::TrainStopReached);
                                }
                            }
                        }
                    }
                }
                MoverKind::Wall { .. } => {}
                MoverKind::RotatingDoor {
                    phase,
                    angles_closed,
                    angles_open,
                    wait_timer,
                    ..
                } => match *phase {
                    LinearPhase::MovingUp => {
                        let (v, reached) =
                            linear_step_vel(m.angles, *angles_open, m.spec.speed, dt);
                        ang_vel = v;
                        if reached {
                            post_reach = Some(PostReachAction::RotDoorTop);
                        }
                    }
                    LinearPhase::Top => {
                        if m.spec.wait_secs >= 0.0 {
                            *wait_timer -= dt;
                            if *wait_timer <= 0.0 {
                                *phase = LinearPhase::MovingDown;
                            }
                        }
                    }
                    LinearPhase::MovingDown => {
                        let (v, reached) =
                            linear_step_vel(m.angles, *angles_closed, m.spec.speed, dt);
                        ang_vel = v;
                        if reached {
                            post_reach = Some(PostReachAction::RotDoorBottom);
                        }
                    }
                    LinearPhase::Bottom => {}
                },
                MoverKind::ContinuousRotator {
                    active,
                    axis,
                    reverse,
                    ..
                } => {
                    if *active {
                        let sign = if *reverse { -1.0 } else { 1.0 };
                        ang_vel = scale3(*axis, m.spec.speed * sign);
                    }
                }
                MoverKind::HipnoticPivot {
                    mode,
                    base_angles,
                    target_angles,
                    duration_secs,
                    progress,
                    opening,
                    active,
                    stops,
                    current_stop,
                    ..
                } => {
                    if *active {
                        match *mode {
                            HipnoticPivotMode::RotateDoor => {
                                let dur = (*duration_secs).max(0.05);
                                let next_p = if *opening {
                                    (*progress + dt / dur).min(1.0)
                                } else {
                                    (*progress - dt / dur).max(0.0)
                                };
                                let delta_p = next_p - *progress;
                                *progress = next_p;
                                let total_diff = sub3(*target_angles, *base_angles);
                                ang_vel = scale3(total_diff, delta_p / dt);
                                if (*opening && *progress >= 1.0) || (!*opening && *progress <= 0.0)
                                {
                                    *active = false;
                                }
                            }
                            HipnoticPivotMode::RotateEntity | HipnoticPivotMode::MoveWall => {
                                ang_vel = *target_angles;
                            }
                            HipnoticPivotMode::RotateTrain => {
                                if !stops.is_empty() {
                                    let stop = &stops[*current_stop];
                                    let spd = stop.speed.unwrap_or(m.spec.speed);
                                    let (v, reached) =
                                        linear_step_vel(m.origin, stop.origin, spd, dt);
                                    lin_vel = v;
                                    if let Some(rot) = stop.rotate_deg_per_sec {
                                        ang_vel = rot;
                                    }
                                    if reached {
                                        *current_stop = (*current_stop + 1) % stops.len();
                                    }
                                }
                            }
                        }
                    }
                }
                MoverKind::Buzzsaw {
                    axis,
                    active,
                    pos_a,
                    pos_b,
                    going_to_b,
                } => {
                    if *active {
                        ang_vel = scale3(*axis, 360.0);
                        let target_pos = if *going_to_b { *pos_b } else { *pos_a };
                        let (v, reached) = linear_step_vel(m.origin, target_pos, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            *going_to_b = !*going_to_b;
                        }
                    }
                }
                MoverKind::MovingWater {
                    phase,
                    pos_closed,
                    pos_open,
                    wait_timer,
                    ..
                } => match *phase {
                    LinearPhase::MovingUp => {
                        let (v, reached) = linear_step_vel(m.origin, *pos_open, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            *phase = LinearPhase::Top;
                            *wait_timer = m.spec.wait_secs;
                        }
                    }
                    LinearPhase::Top => {
                        if m.spec.wait_secs >= 0.0 {
                            *wait_timer -= dt;
                            if *wait_timer <= 0.0 {
                                *phase = LinearPhase::MovingDown;
                            }
                        }
                    }
                    LinearPhase::MovingDown => {
                        let (v, reached) = linear_step_vel(m.origin, *pos_closed, m.spec.speed, dt);
                        lin_vel = v;
                        if reached {
                            *phase = LinearPhase::Bottom;
                        }
                    }
                    LinearPhase::Bottom => {}
                },
                MoverKind::Conveyor {
                    movedir, active, ..
                } => {
                    if *active {
                        let push_delta = scale3(*movedir, m.spec.speed * dt);
                        for r in riders.iter_mut() {
                            if r.on_ground && r.ground_entity == Some(m.id) {
                                r.origin = add3(r.origin, push_delta);
                                events.push(MoverEvent::ConveyorPush {
                                    mover: m.id,
                                    rider: r.id,
                                    delta: push_delta,
                                });
                            }
                        }
                    }
                }
                MoverKind::FallingObject {
                    released,
                    release_delay,
                    gravity,
                    velocity,
                    landed,
                    ..
                } => {
                    if !*landed {
                        if !*released && *release_delay > 0.0 {
                            *release_delay -= dt;
                            if *release_delay <= 0.0 {
                                *released = true;
                            }
                        }
                        if *released {
                            // Check if ground support directly underneath has opened (`func_object_release`).
                            let cur_bounds = world
                                .submodel(m.submodel_id)
                                .map(|sm| sm.local_bounds)
                                .unwrap_or_default();
                            world.set_submodel_solid(m.submodel_id, false);
                            let probe = TraceProfile::aabb(
                                cur_bounds.min,
                                cur_bounds.max,
                                ContentMask::MASK_SOLID,
                            )
                            .with_pass(Some(m.id), None);
                            let down_test = world.trace(
                                m.origin,
                                vec3(m.origin.x, m.origin.y, m.origin.z - 1.0),
                                &probe,
                            );
                            world.set_submodel_solid(m.submodel_id, m.solid);
                            if down_test.fraction < 1.0 && velocity.z <= 0.0 {
                                // Still resting on solid support!
                                velocity.z = 0.0;
                            } else {
                                // `SV_AddGravity`: accelerate downward and sweep to floor!
                                velocity.z -= *gravity * dt;
                                let desired = add3(m.origin, scale3(*velocity, dt));
                                world.set_submodel_solid(m.submodel_id, false);
                                let tr = world.trace(m.origin, desired, &probe);
                                world.set_submodel_solid(m.submodel_id, m.solid);
                                let actual_delta = sub3(tr.endpos, m.origin);
                                lin_vel = scale3(actual_delta, 1.0 / dt);
                                if tr.fraction < 1.0 && tr.plane_normal.z >= 0.7 {
                                    *landed = true;
                                    *velocity = vec3(0.0, 0.0, 0.0);
                                }
                            }
                        }
                    }
                }
                MoverKind::Pendulum {
                    axis,
                    amplitude_deg,
                    angular_freq,
                    phase_rad,
                    elapsed,
                } => {
                    let prev_angle = *amplitude_deg * (*angular_freq * *elapsed + *phase_rad).sin();
                    *elapsed += dt;
                    let next_angle = *amplitude_deg * (*angular_freq * *elapsed + *phase_rad).sin();
                    let delta = (next_angle - prev_angle) / dt;
                    ang_vel = scale3(*axis, delta);
                }
                MoverKind::Bobbing {
                    axis,
                    height,
                    period_secs,
                    phase_frac,
                    base_origin,
                    elapsed,
                } => {
                    *elapsed += dt;
                    let period = (*period_secs).max(0.05);
                    let angle = std::f32::consts::TAU * (*elapsed / period + *phase_frac);
                    let target_pos = add3(*base_origin, scale3(*axis, *height * angle.sin()));
                    lin_vel = scale3(sub3(target_pos, m.origin), 1.0 / dt);
                }
                MoverKind::Turret {
                    base_submodel,
                    driver_alive,
                    min_pitch,
                    max_pitch,
                    min_yaw,
                    max_yaw,
                    target_pos,
                    fire_cooldown,
                    projectile_speed,
                    damage,
                    ..
                } => {
                    if *fire_cooldown > 0.0 {
                        *fire_cooldown = (*fire_cooldown - dt).max(0.0);
                    }
                    if *driver_alive {
                        if let Some(tpos) = *target_pos {
                            let delta = sub3(tpos, m.origin);
                            let horiz = (delta.x * delta.x + delta.y * delta.y).sqrt();
                            let desired_yaw = delta
                                .y
                                .atan2(delta.x)
                                .to_degrees()
                                .clamp(*min_yaw, *max_yaw);
                            let desired_pitch = (-delta.z)
                                .atan2(horiz)
                                .to_degrees()
                                .clamp(*min_pitch, *max_pitch);
                            let max_step = m.spec.speed * dt;
                            let dyaw = (desired_yaw - m.angles.y).clamp(-max_step, max_step);
                            let dpitch = (desired_pitch - m.angles.x).clamp(-max_step, max_step);
                            ang_vel = vec3(dpitch / dt, dyaw / dt, 0.0);
                            if let Some(base_sm) = *base_submodel {
                                let base_yaw = m.angles.y + dyaw;
                                world.set_submodel_transform(
                                    base_sm,
                                    m.origin,
                                    vec3(0.0, base_yaw, 0.0),
                                );
                            }
                            if dyaw.abs() < 2.0 && dpitch.abs() < 2.0 && *fire_cooldown <= 0.0 {
                                *fire_cooldown = 1.0;
                                let dir = normalize3_or_zero(delta);
                                events.push(MoverEvent::TurretFired {
                                    mover: m.id,
                                    origin: m.origin,
                                    dir,
                                    speed: *projectile_speed,
                                    damage: *damage,
                                });
                            }
                        }
                    }
                }
            }

            // Execute transactional push via `physics::step_pusher`!
            let motion = PusherMotion {
                pusher_id: m.id,
                submodel_id: m.submodel_id,
                linear_velocity: lin_vel,
                angular_velocity: ang_vel,
                dt,
            };
            let crush_damage = m.spec.crush_damage;
            let reverse_on_block = m.spec.reverse_on_block;
            let push_res = step_pusher(
                world,
                &motion,
                &mut m.ltime,
                &m.pusher_profile,
                riders,
                |_pusher, _blocker| BlockedResponse {
                    crush_damage,
                    reverse: reverse_on_block,
                },
            );

            if push_res.rolled_back {
                if let (Some(victim), Some(resp)) = (push_res.blocked_by, push_res.blocked_response)
                {
                    if resp.crush_damage > 0.0 {
                        events.push(MoverEvent::CrushDamage {
                            mover: m.id,
                            victim,
                            damage: resp.crush_damage,
                        });
                    }
                    if resp.reverse {
                        reverse_mover_direction(&mut m.kind);
                    }
                }
                continue;
            }

            if push_res.moved {
                if let Some(sm) = world.submodel(m.submodel_id) {
                    m.origin = sm.origin;
                    m.angles = sm.angles;
                }
            }

            // Apply post-reach transitions only when the step was NOT rolled back!
            if let Some(action) = post_reach {
                match action {
                    PostReachAction::LinearDoorTop => {
                        let mut close_portal = false;
                        if let MoverKind::LinearDoor {
                            phase,
                            wait_timer,
                            start_open,
                            ..
                        } = &mut m.kind
                        {
                            *phase = LinearPhase::Top;
                            *wait_timer = m.spec.wait_secs;
                            // `START_OPEN` doors seal shut at `Top`, closing the area portal (`g_func.cpp:1298-1342`)!
                            close_portal = *start_open;
                        }
                        if close_portal {
                            if let Some(portal_id) = m.spec.area_portal {
                                world.set_area_portal_state(portal_id, false);
                                events.push(MoverEvent::AreaPortalChanged {
                                    mover: m.id,
                                    portal_id,
                                    open: false,
                                });
                            }
                        }
                    }
                    PostReachAction::LinearDoorBottom => {
                        let mut close_portal = false;
                        if let MoverKind::LinearDoor {
                            phase, start_open, ..
                        } = &mut m.kind
                        {
                            *phase = LinearPhase::Bottom;
                            // Normal doors close their area portal at `Bottom`; `START_OPEN` doors do NOT!
                            close_portal = !*start_open;
                        }
                        if close_portal {
                            if let Some(portal_id) = m.spec.area_portal {
                                world.set_area_portal_state(portal_id, false);
                                events.push(MoverEvent::AreaPortalChanged {
                                    mover: m.id,
                                    portal_id,
                                    open: false,
                                });
                            }
                        }
                    }
                    PostReachAction::PlatTop => {
                        if let MoverKind::Platform {
                            phase, wait_timer, ..
                        } = &mut m.kind
                        {
                            *phase = LinearPhase::Top;
                            *wait_timer = m.spec.wait_secs;
                        }
                    }
                    PostReachAction::PlatBottom => {
                        if let MoverKind::Platform { phase, .. } = &mut m.kind {
                            *phase = LinearPhase::Bottom;
                        }
                    }
                    PostReachAction::SecretAdvance(next_stage, timer) => {
                        if let MoverKind::SecretDoor(secret) = &mut m.kind {
                            secret.stage = next_stage;
                            secret.stage_timer = timer;
                        }
                    }
                    PostReachAction::ButtonTop => {
                        if let MoverKind::Button {
                            phase, wait_timer, ..
                        } = &mut m.kind
                        {
                            *phase = LinearPhase::Top;
                            *wait_timer = m.spec.wait_secs;
                        }
                        // Exact `buttons.qc:12`: fires targets at `STATE_TOP`, NOT initial touch!
                        if let Some(ref tgt) = m.target {
                            events.push(MoverEvent::FireTarget {
                                mover: m.id,
                                target: tgt.clone(),
                            });
                        }
                    }
                    PostReachAction::ButtonBottom => {
                        if let MoverKind::Button { phase, .. } = &mut m.kind {
                            *phase = LinearPhase::Bottom;
                        }
                    }
                    PostReachAction::TrainStopReached => {
                        if let MoverKind::Train {
                            stops,
                            current_stop,
                            active,
                            wait_timer,
                            ..
                        } = &mut m.kind
                        {
                            if let Some(stop) = stops.get(*current_stop) {
                                if let Some(ref pt) = stop.pathtarget {
                                    events.push(MoverEvent::FireTarget {
                                        mover: m.id,
                                        target: pt.clone(),
                                    });
                                }
                                if stop.wait_secs < 0.0 {
                                    // `plats.qc:237` / `g_func.c:1542`: `wait == -1` halts train!
                                    *active = false;
                                } else {
                                    *wait_timer = stop.wait_secs;
                                }
                                let next_idx = stop
                                    .next
                                    .as_deref()
                                    .and_then(|name| stops.iter().position(|s| s.name == name))
                                    .unwrap_or((*current_stop + 1) % stops.len());
                                *current_stop = next_idx;
                            }
                        }
                    }
                    PostReachAction::RotDoorTop => {
                        if let MoverKind::RotatingDoor {
                            phase, wait_timer, ..
                        } = &mut m.kind
                        {
                            *phase = LinearPhase::Top;
                            *wait_timer = m.spec.wait_secs;
                        }
                    }
                    PostReachAction::RotDoorBottom => {
                        if let MoverKind::RotatingDoor { phase, .. } = &mut m.kind {
                            *phase = LinearPhase::Bottom;
                        }
                        if let Some(portal_id) = m.spec.area_portal {
                            world.set_area_portal_state(portal_id, false);
                            events.push(MoverEvent::AreaPortalChanged {
                                mover: m.id,
                                portal_id,
                                open: false,
                            });
                        }
                    }
                }
            }
        }

        events
    }
}

enum PostReachAction {
    LinearDoorTop,
    LinearDoorBottom,
    PlatTop,
    PlatBottom,
    SecretAdvance(u8, f32),
    ButtonTop,
    ButtonBottom,
    TrainStopReached,
    RotDoorTop,
    RotDoorBottom,
}

fn linear_step_vel(current: Vec3, target: Vec3, speed: f32, dt: f32) -> (Vec3, bool) {
    let delta = sub3(target, current);
    let dist = length3(delta);
    let step = speed * dt;
    if dist <= step || dist <= 1e-4 {
        (scale3(delta, 1.0 / dt), true)
    } else {
        (scale3(normalize3_or_zero(delta), speed), false)
    }
}

fn reverse_mover_direction(kind: &mut MoverKind) {
    match kind {
        MoverKind::LinearDoor { phase, .. }
        | MoverKind::Platform { phase, .. }
        | MoverKind::RotatingDoor { phase, .. }
        | MoverKind::MovingWater { phase, .. } => match *phase {
            LinearPhase::MovingUp => *phase = LinearPhase::MovingDown,
            LinearPhase::MovingDown => *phase = LinearPhase::MovingUp,
            _ => {}
        },
        MoverKind::Train {
            active,
            block_stops,
            ..
        } if *block_stops => {
            *active = false;
        }
        _ => {}
    }
}

/// Computes Hipnotic rotated world position around `info_rotate` pivot (`hiprot.qc`).
pub fn rotate_around_pivot(local_origin: Vec3, pivot: Vec3, angles: Vec3) -> Vec3 {
    let axes = angle_vectors(vec3(-angles.x, -angles.y, -angles.z));
    let rel = sub3(local_origin, pivot);
    let rotated = vec3(
        dot3(rel, axes.forward),
        -dot3(rel, axes.right),
        dot3(rel, axes.up),
    );
    add3(pivot, rotated)
}

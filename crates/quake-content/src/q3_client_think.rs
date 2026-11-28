// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client think kernels. Pure core of
//! `src/content/q3/team-arena/client-think.ts` (g_active.c): trace masks,
//! command timing, pmove clamps, and intermission zeroes.

use crate::q3_definitions::TEAM_SPECTATOR;
use crate::q3_game_state::{SPEC_FOLLOW, SPEC_SCOREBOARD};

pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | 0x200_0000;
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const CONTENTS_BOTCLIP: i32 = 0x400_000;
pub const CONTENTS_TRIGGER: i32 = 0x4000_0000;
pub const EF_FIRING: i32 = 0x100;
pub const REWARD_FLAGS: i32 = 0x8 | 0x40 | 0x800 | 0x8000 | 0x10000 | 0x20000;
pub const TRIGGER_RANGE: [f64; 3] = [40.0, 40.0, 52.0];
pub const CMD_AHEAD: i32 = 200;
pub const CMD_BEHIND: i32 = 1000;
pub const MSEC_CAP: i32 = 200;
pub const PMOVE_MIN: i32 = 8;
pub const PMOVE_MAX: i32 = 33;
pub const SP_ZERO_AFTER: i32 = 1000;
pub const SP_CENTER_START: i32 = 2000;
pub const SP_CENTER_END: i32 = 2500;
pub const INVULN_HALF: f64 = 42.0;
pub const PM_NORMAL: i32 = 0;
pub const PM_NOCLIP: i32 = 1;
pub const PM_DEAD: i32 = 3;
pub const PM_SPINTERMISSION: i32 = 6;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Clamp a command server time into [time - 1000, time + 200].
pub fn clamp_command_time(server_time: i32, time: i32) -> i32 {
    let mut value = server_time;
    if value > time.wrapping_add(CMD_AHEAD) {
        value = time.wrapping_add(CMD_AHEAD);
    }
    if value < time.wrapping_sub(CMD_BEHIND) {
        value = time.wrapping_sub(CMD_BEHIND);
    }
    value
}

/// Command msec, capped at 200 when positive.
pub fn command_msec(server_time: i32, command_time: i32) -> i32 {
    let msec = server_time.wrapping_sub(command_time);
    if msec > MSEC_CAP {
        MSEC_CAP
    } else {
        msec
    }
}

/// Pmove msec clamp into [8, 33].
pub fn clamp_pmove(msec: i32) -> i32 {
    msec.clamp(PMOVE_MIN, PMOVE_MAX)
}

/// Fixed-pmove rounding: ceil server time to whole pmove steps.
pub fn fixed_command_time(server_time: i32, pmove_msec: i32) -> i32 {
    let steps = server_time.wrapping_add(pmove_msec - 1) / pmove_msec;
    steps * pmove_msec
}

/// Trace mask for the thinking client.
pub fn trace_mask(dead: bool, bot: bool) -> i32 {
    if dead {
        MASK_PLAYERSOLID & !CONTENTS_BODY
    } else if bot {
        MASK_PLAYERSOLID | CONTENTS_BOTCLIP
    } else {
        MASK_PLAYERSOLID
    }
}

/// Single-player intermission zeroing window: nonzero past 1000 ms.
pub fn sp_zeroes(elapsed: i32) -> bool {
    elapsed >= SP_ZERO_AFTER
}

/// Single-player centerview window [2000, 2500] ms.
pub fn sp_centerview(elapsed: i32) -> bool {
    (SP_CENTER_START..=SP_CENTER_END).contains(&elapsed)
}

/// Force-respawn due after the configured seconds.
pub fn force_respawn_due(elapsed: i32, seconds: i32) -> bool {
    seconds > 0 && elapsed > seconds * 1000
}

// --- Live layer: ClientThinkRuntime state machine ---
// Port of `ClientThinkRuntime` in `src/content/q3/team-arena/client-think.ts`
// (`CheckClientThink` masks + command clamps + intermission gates).
// Movement integration and world trace stay behind the host trait.

/// `ClientThinkHost` seam (world trace + pmove dispatch).
pub trait ClientThinkHost {
    /// Trace the player (host BSP).
    fn trace(&self, start: [f64; 3], end: [f64; 3], mask: i32) -> ([f64; 3], [f64; 3], i32);
    /// Advance the player via pmove host step.
    fn pmove(&mut self, client: i32, msec: i32);
}

/// Think snapshot for one client.
#[derive(Clone, Debug, PartialEq)]
pub struct ThinkState {
    pub client: i32,
    pub dead: bool,
    pub bot: bool,
    pub pm_type: i32,
    pub time: i32,
    pub intermission_elapsed: i32,
    pub force_respawn_seconds: i32,
    pub in_intermission: bool,
    pub should_zero: bool,
    pub should_center: bool,
}

/// Live think runtime (pure gates over the kernels).
#[derive(Clone, Debug)]
pub struct ClientThinkRuntime {
    pub time: i32,
    pub intermission_time: i32,
    pub pmove_msec: i32,
}

impl ClientThinkRuntime {
    pub fn new(time: i32, intermission_time: i32) -> Self {
        Self {
            time,
            intermission_time,
            pmove_msec: 16,
        }
    }

    /// Clamped command time for the frame.
    pub fn command_time(&self, server_time: i32) -> i32 {
        clamp_command_time(server_time, self.time)
    }

    /// Pmove msec for the next step.
    pub fn pmove_msec(&self, server_time: i32, command_time: i32) -> i32 {
        clamp_pmove(command_msec(server_time, command_time))
    }

    /// Fixed-step command time.
    pub fn fixed_time(&self, server_time: i32) -> i32 {
        fixed_command_time(server_time, self.pmove_msec)
    }

    /// Trace mask for a think tick.
    pub fn mask(&self, dead: bool, bot: bool) -> i32 {
        trace_mask(dead, bot)
    }

    /// Evaluate one think tick's gates (dead/spectator/intermission).
    pub fn evaluate(&self, state: &ThinkState) -> ThinkDecision {
        let zero = sp_zeroes(state.intermission_elapsed);
        let center = sp_centerview(state.intermission_elapsed);
        let respawn = force_respawn_due(state.intermission_elapsed, state.force_respawn_seconds);
        ThinkDecision {
            should_zero: zero,
            should_center: center,
            should_respawn: respawn,
            mask: self.mask(state.dead, state.bot),
            pm_type: if state.in_intermission {
                PM_SPINTERMISSION
            } else if state.dead {
                PM_DEAD
            } else {
                PM_NORMAL
            },
        }
    }

    /// Intermission elapsed for a state.
    pub fn elapsed(&self, time: i32) -> i32 {
        time.wrapping_sub(self.intermission_time)
    }

    /// Host-loop dispatch for one tick (free `plan_think`).
    pub fn plan_think(
        &self,
        frame: &ClientThinkFrame,
        settings: &ClientThinkSettings,
        input: &ThinkTickInput,
    ) -> ClientThinkPlan {
        plan_think(frame, settings, input)
    }

    /// `clientThink`/`runClient` split (free `should_run_real`).
    pub fn should_run_real(&self, bot: bool, synchronous_clients: bool) -> bool {
        should_run_real(bot, synchronous_clients)
    }
}

/// Think decision for one tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ThinkDecision {
    pub should_zero: bool,
    pub should_center: bool,
    pub should_respawn: bool,
    pub mask: i32,
    pub pm_type: i32,
}

// --- Live types: ClientThinkFrame / ClientThinkSettings / ClientTouchAccess ---
// Port of the exported shapes in `src/content/q3/team-arena/client-think.ts`.
// Host effects (pool/world/spatial/moveClient/clientEvents/respawn and the
// intermission/spectator/inactivity hooks) have no seam in this crate and
// stay behind the returned `ClientThinkPlan` below — never faked here.

/// `ClientThinkFrame` in `client-think.ts`: per-frame time snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientThinkFrame {
    pub time: i32,
    pub intermission_time: i32,
    pub intermission_queued: i32,
}

impl ClientThinkFrame {
    pub fn new(time: i32, intermission_time: i32, intermission_queued: i32) -> Self {
        Self {
            time,
            intermission_time,
            intermission_queued,
        }
    }
}

/// `ClientThinkSettings` in `client-think.ts`: host-supplied cvars/rules.
/// `ladders` is `None` when the TS host omits it; `ladders_enabled` mirrors
/// `settings.ladders !== false`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClientThinkSettings {
    pub debug_move: i32,
    pub ladders: Option<bool>,
    pub synchronous_clients: bool,
    pub pmove_fixed: bool,
    pub pmove_msec: i32,
    pub gravity: f64,
    pub speed: f64,
    pub dmflags: i32,
    pub smooth_clients: bool,
    pub force_respawn_seconds: i32,
    pub single_player: bool,
}

impl ClientThinkSettings {
    pub fn new(
        debug_move: i32,
        ladders: Option<bool>,
        synchronous_clients: bool,
        pmove_fixed: bool,
        pmove_msec: i32,
        gravity: f64,
        speed: f64,
        dmflags: i32,
        smooth_clients: bool,
        force_respawn_seconds: i32,
        single_player: bool,
    ) -> Self {
        Self {
            debug_move,
            ladders,
            synchronous_clients,
            pmove_fixed,
            pmove_msec,
            gravity,
            speed,
            dmflags,
            smooth_clients,
            force_respawn_seconds,
            single_player,
        }
    }

    pub fn ladders_enabled(&self) -> bool {
        self.ladders.unwrap_or(true)
    }
}

/// Native entity view behind `ClientTouchAccess::native` (TS `GameEntity |
/// null`): the fields `touchTriggers` reads off the hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeTouch {
    /// `entity.r.contents`; trigger hits need `CONTENTS_TRIGGER`.
    pub contents: i32,
    /// `entity.s.eType` (`ET_ITEM` thins by box, `ET_TEAM` is a door trigger).
    pub e_type: i32,
    /// Whether the native carries a touch function (`entity.touch !== null`).
    pub has_touch: bool,
}

/// `ClientTouchAccess` in `client-think.ts`. Actor ids are entity slots.
pub trait ClientTouchAccess {
    fn native(&self, actor: i32) -> Option<NativeTouch>;
    fn is_trigger(&self, actor: i32) -> bool;
    fn touch(&mut self, touched: i32, other: i32);
}

// --- Live dispatch: `ClientThinkRuntime` host-loop plan ---
// Pure decision order of `clientThinkReal` in `client-think.ts` (clamp ->
// msec -> pmove -> fixed -> intermission -> spectator -> simulate) plus the
// `clientThink`/`runClient` split. `InvalidFixedPmove` is TS's `RangeError`
// for a non-positive cached pmove msec under fixed stepping.

/// `clientThink` immediate dispatch: bots and synchronous clients defer to
/// `runClient`; everyone else runs `clientThinkReal` now.
pub fn should_run_real(bot: bool, synchronous_clients: bool) -> bool {
    !bot && !synchronous_clients
}

/// Dispatch target for one think tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThinkAction {
    /// `pers.connected !== CONNECTED`: nothing happens.
    SkipNotConnected,
    /// Msec below 1 without `FOLLOW`: nothing happens.
    SkipNoMsec,
    /// Fixed pmove with a non-positive cached msec (TS `RangeError`).
    InvalidFixedPmove,
    /// `frame.intermissionTime !== 0`: host `intermissionThink`.
    Intermission,
    /// `sessionTeam === TEAM_SPECTATOR`: host `spectatorThink` (skipped on
    /// the scoreboard).
    Spectate,
    /// Full `moveClient` path; `needs_inactivity_check` gates `checkInactivity`.
    Simulate,
}

/// Pure inputs for `plan_think`. `speed_multiplier` is the host value
/// (`host.speedMultiplier?.(actor) ?? clientSpeedMultiplier(ps)` in TS).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThinkTickInput {
    pub connected: bool,
    pub command_server_time: i32,
    pub command_time: i32,
    pub spectator_state: i32,
    pub session_team: i32,
    pub pmove_fixed: bool,
    pub bot: bool,
    pub noclip: bool,
    pub health: i32,
    pub speed_multiplier: f64,
}

/// Returned host-loop plan for one think tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientThinkPlan {
    pub action: ThinkAction,
    pub clamped_server_time: i32,
    pub msec: i32,
    /// Clamped `[8, 33]`; `pmove_needs_set` is the host `setPmoveMsec` seam.
    pub pmove_msec: i32,
    pub pmove_needs_set: bool,
    pub fixed_active: bool,
    pub fixed_server_time: Option<i32>,
    pub mask: i32,
    pub pm_type: i32,
    pub gravity: i32,
    pub speed: i32,
    pub no_footsteps: bool,
    /// `Spectate` only: `spectatorState !== SCOREBOARD`.
    pub spectator_think: bool,
    /// True only on the path that reaches `checkInactivity` before simulate.
    pub needs_inactivity_check: bool,
}

/// Pure `clientThinkReal` dispatch over the kernels above.
pub fn plan_think(
    frame: &ClientThinkFrame,
    settings: &ClientThinkSettings,
    input: &ThinkTickInput,
) -> ClientThinkPlan {
    let clamped = clamp_command_time(input.command_server_time, frame.time);
    let pmove = clamp_pmove(settings.pmove_msec);
    let fixed_active = settings.pmove_fixed || input.pmove_fixed;
    let mut plan = ClientThinkPlan {
        action: ThinkAction::SkipNotConnected,
        clamped_server_time: clamped,
        msec: 0,
        pmove_msec: pmove,
        pmove_needs_set: pmove != settings.pmove_msec,
        fixed_active,
        fixed_server_time: None,
        mask: MASK_PLAYERSOLID,
        pm_type: PM_NORMAL,
        gravity: f(settings.gravity) as i32,
        speed: f(settings.speed) as i32,
        no_footsteps: (settings.dmflags & 32) != 0,
        spectator_think: false,
        needs_inactivity_check: false,
    };
    if !input.connected {
        return plan;
    }
    let raw = clamped.wrapping_sub(input.command_time);
    if raw < 1 && input.spectator_state != SPEC_FOLLOW {
        plan.action = ThinkAction::SkipNoMsec;
        plan.msec = raw;
        return plan;
    }
    plan.msec = command_msec(clamped, input.command_time);
    if fixed_active {
        // `trap_Cvar_Set` leaves the cached value alone in TS, so the
        // fixed rounding reads the raw setting, not the clamped pmove.
        if settings.pmove_msec <= 0 {
            plan.action = ThinkAction::InvalidFixedPmove;
            return plan;
        }
        plan.fixed_server_time = Some(fixed_command_time(clamped, settings.pmove_msec));
    }
    if frame.intermission_time != 0 {
        plan.action = ThinkAction::Intermission;
        return plan;
    }
    if input.session_team == TEAM_SPECTATOR {
        plan.action = ThinkAction::Spectate;
        plan.spectator_think = input.spectator_state != SPEC_SCOREBOARD;
        return plan;
    }
    plan.action = ThinkAction::Simulate;
    plan.needs_inactivity_check = true;
    plan.pm_type = if input.noclip {
        PM_NOCLIP
    } else if input.health <= 0 {
        PM_DEAD
    } else {
        PM_NORMAL
    };
    plan.mask = trace_mask(plan.pm_type == PM_DEAD, input.bot);
    if input.speed_multiplier != 1.0 {
        plan.speed = f(f(plan.speed as f64) * f(input.speed_multiplier)) as i32;
    }
    plan
}

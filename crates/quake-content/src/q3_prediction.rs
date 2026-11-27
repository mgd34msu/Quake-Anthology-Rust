// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 prediction kernels. Pure core of
//! `src/content/q3/presentation/prediction.ts` (cg_predict.c): command
//! ring, solid unpacking, interpolation fractions, trace hit selection,
//! point-contents accumulation, trigger classification, item-pickup
//! application, error decay, event-sequence checks, and the
//! predict-vs-interpolate branch. Collision traces, player-state copies,
//! mover adjustment (`q3_entities::adjust_position_for_mover`), item
//! grab/touch predicates (`crate::can_item_be_grabbed`,
//! `crate::player_touches_item`), and jump-pad touches
//! (`crate::touch_jump_pad`) are sibling-owned legs and are reused,
//! not duplicated, here.

pub const SOLID_BMODEL: i32 = 0xff_ffff;
pub const CONTENTS_BODY: i32 = 0x200_0000;
pub const MASK_PLAYERSOLID: i32 = 1 | 0x10000 | CONTENTS_BODY;
pub const CMD_RING: i32 = 64;
pub const BOX_MODEL_CAP: usize = 256;
pub const ENTITYNUM_WORLD: i32 = 1022;
pub const ENTITYNUM_NONE: i32 = 1023;
/// `MoveFlags.FOLLOW` (`src/movement/q3/constants.ts`): demo/follow
/// forces interpolation without grabbing view angles.
pub const MOVE_FLAG_FOLLOW: i32 = 4096;
/// `MoveType.PM_NORMAL` (`src/movement/q3/constants.ts`).
pub const PM_NORMAL: i32 = 0;
/// `MoveType.PM_SPECTATOR`.
pub const PM_SPECTATOR: i32 = 2;
/// `MoveType.PM_DEAD`; dead players drop the body contents mask.
pub const PM_DEAD: i32 = 3;
/// `EV_ITEM_PICKUP` (`src/content/q3/base/shared/player-state.ts`
/// event table, `q3_player_state::EVENT_NAMES` index 19).
pub const EV_ITEM_PICKUP: i32 = 19;
/// `entity.eFlags |= 0x80` marker set by `sourceTouchItem`.
pub const ITEM_PICKUP_EFLAGS: i32 = 0x80;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Command ring slot for a command number.
pub fn command_slot(number: i32) -> usize {
    (number & 63) as usize
}

/// Oldest readable command number (numbers at or below are stale).
pub fn oldest_command(current: i32) -> i32 {
    current.wrapping_sub(CMD_RING)
}

/// Whether a command number is still readable.
pub fn command_readable(current: i32, number: i32) -> bool {
    number <= current && number > oldest_command(current)
}

/// Solid x extent: low byte.
pub fn solid_x(solid: i32) -> i32 {
    solid & 255
}

/// Solid z-down extent: second byte.
pub fn solid_zd(solid: i32) -> i32 {
    (solid >> 8) & 255
}

/// Solid z-up extent: third byte minus 32.
pub fn solid_zu(solid: i32) -> i32 {
    ((solid >> 16) & 255) - 32
}

/// Box model cache cleared once 256 models are held.
pub fn clear_box_cache(count: usize) -> bool {
    count >= BOX_MODEL_CAP
}

/// Interpolation fraction between snapshots.
pub fn interpolation_fraction(time: i32, from: i32, to: i32) -> f64 {
    let elapsed = time.wrapping_sub(from);
    let span = to.wrapping_sub(from);
    f(f(elapsed as f64) / f(span as f64))
}

/// Bob-cycle wrap: short forward cycles wrap by 256.
pub fn bob_cycle(b_previous: i32, b_next: i32) -> i32 {
    if b_next < b_previous {
        b_next.wrapping_add(256)
    } else {
        b_next
    }
}

/// Whether the snapshot player state follows (`pmFlags & FOLLOW`).
pub fn is_follow(pm_flags: i32) -> bool {
    (pm_flags & MOVE_FLAG_FOLLOW) != 0
}

/// `predictPlayerState` branch: `None` means run the command window,
/// `Some(false)` interpolates without grabbing view angles
/// (demo playback or follow), `Some(true)` interpolates grabbing
/// them (noPredict or synchronous clients). Mirrors the TS order:
/// demo/FOLLOW first, then noPredict/synchronous.
pub fn interpolate_grab_angles(settings: &PredictionSettings, pm_flags: i32) -> Option<bool> {
    if settings.demo_playback || is_follow(pm_flags) {
        Some(false)
    } else if settings.no_predict || settings.synchronous_clients {
        Some(true)
    } else {
        None
    }
}

/// `interpolateVector` (`src/core/math.ts` / sibling
/// `quake_movement::q3_prediction_interp::interpolate_vector`):
/// per-component binary32 lerp of origin/velocity.
pub fn interpolate_vector(a: [f64; 3], b: [f64; 3], fraction: f64) -> [f64; 3] {
    quake_movement::q3_prediction_interp::interpolate_vector(a, b, fraction as f32)
}

/// `lerpAngleRule(a, b, fraction, "float")` for view angles.
pub fn lerp_angle(a: f64, b: f64, fraction: f64) -> f64 {
    quake_core::math::lerp_angle_rule(
        a as f32,
        b as f32,
        fraction as f32,
        quake_core::math::LerpAngleRule::Float,
    ) as f64
}

/// World-trace entity default: `ENTITYNUM_WORLD` unless fraction is 1.
pub fn world_trace_entity_num(fraction: f64) -> i32 {
    if fraction != 1.0 {
        ENTITYNUM_WORLD
    } else {
        ENTITYNUM_NONE
    }
}

/// Trace solidity (`MovementTrace.solidity`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceSolidity {
    Clear,
    StartSolid,
    AllSolid,
}

/// Trace hit carried through `PredictionRuntime::trace`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TraceHit {
    pub fraction: f64,
    pub solidity: TraceSolidity,
    pub entity_num: i32,
}

/// `PredictionRuntime::trace` hit-selection rule: an all-solid probe
/// or a strictly nearer hit wins; a non-clear probe only demotes the
/// current hit to start-solid. Returns the winner and whether the
/// caller must stop (current hit became all-solid).
pub fn trace_hit_update(current: TraceHit, candidate: TraceHit) -> (TraceHit, bool) {
    let mut next = current;
    if candidate.solidity == TraceSolidity::AllSolid || candidate.fraction < current.fraction {
        next = candidate;
    } else if candidate.solidity != TraceSolidity::Clear
        && current.solidity != TraceSolidity::AllSolid
    {
        next.solidity = TraceSolidity::StartSolid;
    }
    (next, next.solidity == TraceSolidity::AllSolid)
}

/// `pointContents` model-source gate: only bmodel solids with a
/// model contribute `transformedPointContents`; the passed entity
/// is always skipped.
pub fn model_point_contents_applies(
    pass_entity: i32,
    entity_number: i32,
    solid: i32,
    modelindex: i32,
) -> bool {
    entity_number != pass_entity && solid == SOLID_BMODEL && modelindex != 0
}

/// `pointContents` accumulation step: model contents OR into the
/// running contents.
pub fn point_contents_or(contents: i32, model_contents: i32) -> i32 {
    contents | model_contents
}

/// `touchTriggerPrediction` gate: returns `Some(spectator)` when the
/// sweep applies, `None` when the TS early return fires
/// (dead, or neither normal nor spectator).
pub fn trigger_gate(health: i32, pm_type: i32) -> Option<bool> {
    if health <= 0 {
        return None;
    }
    let spectator = pm_type == PM_SPECTATOR;
    if pm_type != PM_NORMAL && !spectator {
        return None;
    }
    Some(spectator)
}

/// `touchTriggerPrediction` entity classification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TriggerClass {
    /// `ET_ITEM` for a non-spectator: item path.
    Item,
    /// Brush trigger trace hit is non-clear; `ET_TELEPORT_TRIGGER`.
    Teleport,
    /// Brush trigger trace hit is non-clear; `ET_PUSH_TRIGGER`.
    Push,
    /// Brush trigger trace hit is non-clear; other entity types.
    Other,
    /// Skipped: not a bmodel or no model.
    Skip,
}

/// Classify one trigger entity. Spectators fall through the item
/// branch into the bmodel check, exactly like the TS code.
pub fn classify_trigger(e_type: i32, solid: i32, modelindex: i32, spectator: bool) -> TriggerClass {
    if e_type == ET_ITEM && !spectator {
        return TriggerClass::Item;
    }
    if solid != SOLID_BMODEL || modelindex == 0 {
        return TriggerClass::Skip;
    }
    if e_type == ET_TELEPORT_TRIGGER {
        TriggerClass::Teleport
    } else if e_type == ET_PUSH_TRIGGER {
        TriggerClass::Push
    } else {
        TriggerClass::Other
    }
}

/// Whether a trigger-trace probe counts as solid contact
/// (TS `if (trace.solidity === "clear") continue`).
pub fn trigger_trace_blocks(solidity: TraceSolidity) -> bool {
    solidity != TraceSolidity::Clear
}

/// Jump-pad reset condition at the end of `touchTriggerPrediction`.
pub fn jumppad_reset_needed(jumppad_frame: i32, pmove_framecount: i32) -> bool {
    jumppad_frame != pmove_framecount
}

/// Prediction-miss threshold: `length > f32(0.1)`.
pub fn is_prediction_miss(delta_length: f64) -> bool {
    f(delta_length) > f(0.1)
}

/// Error-decay fraction: `(decayValue - elapsed) / decayValue`
/// under binary32 rounding, floored at zero (no upper clamp).
pub fn error_decay_fraction(error_decay_value: f64, elapsed_ms: i32) -> f64 {
    let mut fraction = f(f(f(error_decay_value) - f(elapsed_ms as f64)) / f(error_decay_value));
    if fraction < 0.0 {
        fraction = 0.0;
    }
    fraction
}

/// `Double prediction decay` warning condition.
pub fn warn_double_decay(fraction: f64, show_miss: i32) -> bool {
    fraction > 0.0 && show_miss != 0
}

/// Dropped-event warning: `ps.eventSequence > old.eventSequence + 2`.
pub fn warn_dropped_event(ps_event_sequence: i32, old_event_sequence: i32) -> bool {
    ps_event_sequence > old_event_sequence.wrapping_add(2)
}

/// Double-event warning: `state.eventSequence > ps.eventSequence`.
pub fn warn_double_event(state_event_sequence: i32, ps_event_sequence: i32) -> bool {
    state_event_sequence > ps_event_sequence
}

/// Effects applied by `sourceTouchItem` after the gate passes:
/// `ps.addEvent(EV_ITEM_PICKUP, modelindex)`, `eFlags |= 0x80`,
/// `miscTime = time`, and for weapons the owned-bit set plus
/// `ammo == 0 -> 1`. The event is host-owned; this is the
/// remaining scalar state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ItemPickupEffects {
    pub e_flags: i32,
    pub weapon_stats: i32,
    pub ammo: i32,
}

/// Apply `sourceTouchItem` scalar effects. `weapon_stats` / `ammo`
/// are the current slot values; `is_weapon` selects the IT_WEAPON
/// arm (`statSchema(...).weapons` slot, owned by the caller via
/// `q3_def::stat_schema`), `tag` is the item tag.
pub fn apply_item_pickup(
    e_flags: i32,
    is_weapon: bool,
    weapon_stats: i32,
    ammo: i32,
    tag: i32,
) -> ItemPickupEffects {
    let mut out = ItemPickupEffects {
        e_flags: e_flags | ITEM_PICKUP_EFLAGS,
        weapon_stats,
        ammo,
    };
    if is_weapon {
        out.weapon_stats |= 1 << tag;
        if ammo == 0 {
            out.ammo = 1;
        }
    }
    out
}

// --- Live layer: ClientCommandHistory + PredictionRuntime ---
// Port of `ClientCommandHistory` / `PredictionRuntime` in
// `src/content/q3/presentation/prediction.ts`: the 64-slot command ring,
// box-model cache, and prediction gating over `PredictionHost`.

use std::collections::HashMap;

use quake_movement::q3_prediction_interp::{
    clamp_movement_milliseconds, in_command_window, is_backup_exceeded, round_up_fixed_time,
};

use crate::q3_def::{ET_ITEM, ET_PUSH_TRIGGER, ET_TELEPORT_TRIGGER};

/// One predicted user command.
#[derive(Clone, Debug, PartialEq)]
pub struct PredCommand {
    pub server_time: i32,
    pub angles: [f64; 3],
    pub buttons: i32,
    pub weapon: i32,
    pub forward: i32,
    pub right: i32,
    pub up: i32,
}

impl Default for PredCommand {
    fn default() -> Self {
        Self {
            server_time: 0,
            angles: [0.0, 0.0, 0.0],
            buttons: 0,
            weapon: 0,
            forward: 0,
            right: 0,
            up: 0,
        }
    }
}

/// Prediction settings snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PredictionSettings {
    pub game_type: i32,
    pub dm_flags: i32,
    pub demo_playback: bool,
    pub no_predict: bool,
    pub synchronous_clients: bool,
    pub predict_items: bool,
    pub pmove_fixed: bool,
    pub pmove_msec: i32,
    /// `ladders?` in `prediction.ts`: `None` is the TS `undefined`
    /// (ladder motion defaults on); `Some(false)` is an explicit
    /// opt-out. `bool` cannot represent `undefined`, so hosts must
    /// spell out `Some(false)` to turn ladder motion off.
    pub ladders: Option<bool>,
    pub error_decay_integer: i32,
    pub error_decay_value: f64,
    pub show_miss: i32,
}

/// `settings.ladders !== false` in `prediction.ts`: ladders default
/// on, including when the cvar is unset.
pub fn ladders_enabled(settings: &PredictionSettings) -> bool {
    settings.ladders != Some(false)
}

/// `commandTiming` in `movement-host.ts`: Q3 fixed-step timing or the
/// provider's own clock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CommandTiming {
    #[default]
    Q3,
    Provider,
}

/// `PredictionHost` seam (movement + item prediction + transition).
pub trait PredictionHost {
    fn move_player(
        &mut self,
        forward: i32,
        right: i32,
        up: i32,
        buttons: i32,
        mask: i32,
        msec: Option<i32>,
        no_footsteps: bool,
        ladders: bool,
        gauntlet_hit: bool,
    ) -> (i32, i32, i32);
    fn update_view_angles(&mut self, yaw: f64);
    fn predict_item(&mut self, entity_number: i32);
    fn transition_player_state(&mut self, pm_flags: i32) -> bool;
    fn warn(&mut self, text: &str);
    fn set_pmove_msec(&mut self, msec: i32);
    /// `commands` in `prediction.ts`: the CMD_BACKUP source.
    fn commands(&self) -> &dyn CommandSource;
    /// `settings` in `prediction.ts`.
    fn settings(&self) -> PredictionSettings;
    /// `commandTiming` in `movement-host.ts` (`PresentationMovementHost`).
    fn command_timing(&self) -> CommandTiming;
}

/// `ClientCommandHistory` — the owned 64-slot CMD_BACKUP ring.
#[derive(Debug)]
pub struct ClientCommandHistory {
    ring: [PredCommand; CMD_RING as usize],
    number: i32,
}

impl Default for ClientCommandHistory {
    fn default() -> Self {
        Self {
            ring: std::array::from_fn(|_| PredCommand::default()),
            number: 0,
        }
    }
}

impl ClientCommandHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn current_number(&self) -> i32 {
        self.number
    }

    /// `append` — advance and store.
    pub fn append(&mut self, command: PredCommand) -> i32 {
        self.number = self.number.wrapping_add(1);
        self.ring[command_slot(self.number)] = command;
        self.number
    }

    /// `read` — bounds-checked copy.
    pub fn read(&self, number: i32) -> Result<Option<PredCommand>, String> {
        if number > self.number {
            return Err(format!("CL_GetUserCmd: {} >= {}", number, self.number));
        }
        if number <= oldest_command(self.number) {
            return Ok(None);
        }
        Ok(Some(self.ring[command_slot(number)].clone()))
    }

    /// Slot lookup for prediction (`requiredCommand` source).
    pub fn peek(&self, number: i32) -> Option<PredCommand> {
        if !command_readable(self.number, number) {
            return None;
        }
        Some(self.ring[command_slot(number)].clone())
    }
}

/// `CommandSource` in `prediction.ts`: the CMD_BACKUP source behind
/// `PredictionHost.commands`. `read` returns `Ok(Some)` on hit,
/// `Ok(None)` for a stale slot (TS `null`), and `Err` where TS
/// throws (`CL_GetUserCmd` on a future number). The TS non-integer
/// `RangeError` is vacuous for the `i32` number; the unwritten-slot
/// throw is unreachable because the ring is pre-filled.
pub trait CommandSource {
    /// `currentNumber`.
    fn current_number(&self) -> i32;
    /// `read` — bounds-checked copy.
    fn read(&self, number: i32) -> Result<Option<PredCommand>, String>;
}

impl CommandSource for ClientCommandHistory {
    fn current_number(&self) -> i32 {
        self.number
    }

    fn read(&self, number: i32) -> Result<Option<PredCommand>, String> {
        ClientCommandHistory::read(self, number)
    }
}

/// One snapshot entity row for `buildSolidList` in `prediction.ts`:
/// the `snapshot.entities` entry (`number`) plus the `entityAt`
/// lookups `currentState.eType` and `nextState.solid`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolidListRow {
    pub number: i32,
    pub e_type: i32,
    pub next_solid: i32,
}

/// `buildSolidList` plan: snapshot-ordered solid/trigger entity
/// numbers. `PredictionRuntime::apply_solid_list` warms the plan
/// into the runtime's `solidEntities` / `triggerEntities` lists.
#[derive(Clone, Debug, PartialEq)]
pub struct SolidListPlan {
    pub solids: Vec<i32>,
    pub triggers: Vec<i32>,
}

/// Snapshot selection for `buildSolidList`: the next snapshot wins
/// unless a teleport gate applies.
pub fn use_next_snapshot(
    has_next: bool,
    next_frame_teleport: bool,
    this_frame_teleport: bool,
) -> bool {
    has_next && !next_frame_teleport && !this_frame_teleport
}

/// `buildSolidList`: `ET_ITEM` / `ET_PUSH_TRIGGER` /
/// `ET_TELEPORT_TRIGGER` rows go to triggers; other rows with
/// nonzero next solid go to solids. `None` is the TS
/// "CG_BuildSolidList requires a snapshot" throw.
pub fn build_solid_list(rows: Option<&[SolidListRow]>) -> Result<SolidListPlan, String> {
    let rows = rows.ok_or_else(|| "CG_BuildSolidList requires a snapshot".to_string())?;
    let mut plan = SolidListPlan {
        solids: Vec::new(),
        triggers: Vec::new(),
    };
    for row in rows {
        if row.e_type == ET_ITEM
            || row.e_type == ET_PUSH_TRIGGER
            || row.e_type == ET_TELEPORT_TRIGGER
        {
            plan.triggers.push(row.number);
        } else if row.next_solid != 0 {
            plan.solids.push(row.number);
        }
    }
    Ok(plan)
}

/// `requiredCommand` in `prediction.ts`: a stale slot (TS `null`)
/// breaks the CMD_BACKUP window contract.
pub fn required_command(source: &dyn CommandSource, number: i32) -> Result<PredCommand, String> {
    match source.read(number)? {
        Some(command) => Ok(command),
        None => Err("Prediction command source violated its CMD_BACKUP window".to_string()),
    }
}

/// `interpolatePlayerState` view-angle grab (TS
/// `src/content/q3/presentation/prediction.ts` `interpolatePlayerState`):
/// fetch `requiredCommand(host.commands.currentNumber)` and push its yaw
/// through `PresentationMovementHost.updateViewAngles`. Returns the
/// fetched command for inspection.
pub fn grab_interpolated_angles<H: PredictionHost>(host: &mut H) -> Result<PredCommand, String> {
    let command = required_command(host.commands(), host.commands().current_number())?;
    host.update_view_angles(command.angles[1]);
    Ok(command)
}

/// `predictPlayerState` trace mask: bodies masked unless the player
/// is dead or spectating.
pub fn prediction_trace_mask(dead_or_spectator: bool) -> i32 {
    if dead_or_spectator {
        MASK_PLAYERSOLID & !CONTENTS_BODY
    } else {
        MASK_PLAYERSOLID
    }
}

/// Fixed-step msec for the predict loop (`pmoveFixed ? msec : null`).
pub fn fixed_msec(settings: &PredictionSettings) -> Option<i32> {
    if settings.pmove_fixed {
        Some(settings.pmove_msec)
    } else {
        None
    }
}

/// No-footsteps flag (`dmFlags & 32`).
pub fn no_footsteps(settings: &PredictionSettings) -> bool {
    (settings.dm_flags & 32) != 0
}

/// `predictPlayerState` PACKET_BACKUP gate: the oldest retained
/// command already predates the snapshot. Warns and returns `true`
/// when prediction must bail.
pub fn check_backup_exceeded<H: PredictionHost>(
    host: &mut H,
    snapshot_command_time: i32,
    time: i32,
) -> Result<bool, String> {
    let settings = host.settings();
    let current = host.commands().current_number();
    let oldest = required_command(host.commands(), current.wrapping_sub(63))?;
    let exceeded = is_backup_exceeded(oldest.server_time, snapshot_command_time, time);
    if exceeded && settings.show_miss != 0 {
        host.warn("exceeded PACKET_BACKUP on commands\n");
    }
    Ok(exceeded)
}

/// `predictPlayerState` pmove-msec repair: clamps the cvar to
/// 8..=33 through the host setter when out of range.
pub fn repair_pmove_msec<H: PredictionHost>(host: &mut H) -> i32 {
    let settings = host.settings();
    let (clamped, changed) = clamp_movement_milliseconds(settings.pmove_msec);
    if changed {
        host.set_pmove_msec(clamped);
    }
    clamped
}

/// `PredictionRuntime` live state.
#[derive(Debug, Default)]
pub struct PredictionRuntime {
    pub time: i32,
    pub physics_time: i32,
    pub command: PredCommand,
    /// `originalServerTime` for the in-flight command window
    /// (`prediction.ts` `predictPlayerState`): the pre-rounding
    /// `command.serverTime` captured before Q3 fixed-step rounding.
    /// `consume_command_window` refreshes it on each replayed command.
    pub original_server_time: i32,
    /// `state.hyperspace`: cleared at prediction entry, raised by
    /// teleport-trigger contact.
    pub hyperspace: bool,
    /// `state.validPPS`: one-shot predicted-state initialization.
    pub valid_pps: bool,
    /// `state.predictedError` and `state.predictedErrorTime`.
    pub predicted_error: [f64; 3],
    pub predicted_error_time: i32,
    /// `state.eventSequence` host shadow for double-event repair.
    pub event_sequence: i32,
    box_models: HashMap<i32, (i32, i32, i32)>,
    pub command_history: ClientCommandHistory,
    pub solid_entities: Vec<i32>,
    pub trigger_entities: Vec<i32>,
}

impl PredictionRuntime {
    pub fn new() -> Self {
        Self::default()
    }

    /// `boxModel` cache — cleared once 256 solids are held.
    pub fn box_model(&mut self, solid: i32) -> (i32, i32, i32) {
        if let Some(&cached) = self.box_models.get(&solid) {
            return cached;
        }
        if clear_box_cache(self.box_models.len()) {
            self.box_models.clear();
        }
        let extents = (solid_x(solid), solid_zd(solid), solid_zu(solid));
        self.box_models.insert(solid, extents);
        extents
    }

    /// Box-model cache occupancy.
    pub fn box_model_count(&self) -> usize {
        self.box_models.len()
    }

    /// Whether prediction runs for these settings.
    pub fn should_predict(settings: &PredictionSettings) -> bool {
        !settings.demo_playback && !settings.no_predict && !settings.synchronous_clients
    }

    /// `interpolatePlayerState` teleport gate.
    pub fn teleport_gate(
        next_teleport: bool,
        next_available: bool,
        next_time: i32,
        prev_time: i32,
    ) -> bool {
        next_teleport || !next_available || next_time <= prev_time
    }

    /// Interpolation fraction between snapshots.
    pub fn fraction(&self, time: i32, from: i32, to: i32) -> f64 {
        interpolation_fraction(time, from, to)
    }

    /// Bob-cycle interpolation wrap.
    pub fn bob_interpolated(previous: i32, next: i32, fraction: f64) -> i32 {
        let cycle = bob_cycle(previous, next);
        (f(f(previous as f64) + f(fraction * f((cycle - previous) as f64)))) as i32
    }

    /// Item prediction gate (`touchItem` source).
    pub fn touch_item_allowed(
        settings: &PredictionSettings,
        touches: bool,
        already_touched: bool,
        grabbable: bool,
        missionpack: bool,
        game_type: i32,
        item_tag: i32,
        team: i32,
    ) -> bool {
        if !settings.predict_items || !touches || already_touched || !grabbable {
            return false;
        }
        const GT_CTF: i32 = 4;
        const GT_1FCTF: i32 = 5;
        const GT_HARVESTER: i32 = 7;
        const PW_NEUTRALFLAG: i32 = 9;
        const PW_REDFLAG: i32 = 7;
        const PW_BLUEFLAG: i32 = 8;
        const TEAM_RED: i32 = 1;
        const TEAM_BLUE: i32 = 2;
        if missionpack && game_type == GT_1FCTF && item_tag != PW_NEUTRALFLAG {
            return false;
        }
        if (game_type == GT_CTF || (missionpack && game_type == GT_HARVESTER))
            && ((team == TEAM_RED && item_tag == PW_REDFLAG)
                || (team == TEAM_BLUE && item_tag == PW_BLUEFLAG))
        {
            return false;
        }
        true
    }

    /// Pmove msec setting step: the (post-repair) cvar value. The
    /// fixed-step override is `fixed_msec` (`pmoveFixed ? msec :
    /// null`); the prediction entry clamps the cvar to 8..=33 via
    /// `repair_pmove_msec` before use.
    pub fn pmove_msec(settings: &PredictionSettings) -> i32 {
        settings.pmove_msec
    }

    /// `predictPlayerState` entry: `state.hyperspace = false`.
    pub fn reset_trigger_state(&mut self) {
        self.hyperspace = false;
    }

    /// Teleport-trigger contact during the trigger sweep.
    pub fn note_teleport_trigger(&mut self) {
        self.hyperspace = true;
    }

    /// End-of-sweep jump-pad reset: zeroes the stale frame/entity
    /// pair. Returns whether a reset happened.
    pub fn reset_jumppad(
        &mut self,
        jumppad_frame: &mut i32,
        jumppad_ent: &mut i32,
        pmove_framecount: i32,
    ) -> bool {
        if jumppad_reset_needed(*jumppad_frame, pmove_framecount) {
            *jumppad_frame = 0;
            *jumppad_ent = 0;
            true
        } else {
            false
        }
    }

    /// Mover-carry delta: `sub3(old.origin, adjusted)` length under
    /// prediction-miss threshold comparison.
    pub fn prediction_miss(delta_length: f64) -> bool {
        is_prediction_miss(delta_length)
    }

    /// Error-decay scale for a prediction miss.
    pub fn decay_scale(&self, settings: &PredictionSettings, time: i32) -> f64 {
        let elapsed = time.wrapping_sub(self.predicted_error_time);
        error_decay_fraction(settings.error_decay_value, elapsed)
    }

    /// `touchItem` host dispatch (TS
    /// `src/content/q3/presentation/prediction.ts` `touchItem` /
    /// `sourceTouchItem`): gate via `touch_item_allowed` (the decomposed
    /// sibling predicates `touches` / `grabbable` and the CTF/missionpack
    /// rules), then hand the item to `PredictionHost::predict_item`.
    /// Returns whether the item was dispatched. The host applies the
    /// pickup scalar effects via `apply_item_pickup`.
    pub fn touch_item<H: PredictionHost>(
        &self,
        host: &mut H,
        entity_number: i32,
        settings: &PredictionSettings,
        touches: bool,
        already_touched: bool,
        grabbable: bool,
        missionpack: bool,
        game_type: i32,
        item_tag: i32,
        team: i32,
    ) -> bool {
        let allowed = Self::touch_item_allowed(
            settings,
            touches,
            already_touched,
            grabbable,
            missionpack,
            game_type,
            item_tag,
            team,
        );
        if allowed {
            host.predict_item(entity_number);
        }
        allowed
    }

    /// `buildSolidList` host application: rebuild the solid/trigger
    /// lists from the selected snapshot rows. Callers select the next
    /// snapshot's rows when `use_next_snapshot` holds; the plan is
    /// returned for inspection.
    pub fn apply_solid_list(
        &mut self,
        rows: Option<&[SolidListRow]>,
    ) -> Result<SolidListPlan, String> {
        let plan = build_solid_list(rows)?;
        self.solid_entities.clear();
        self.solid_entities.extend_from_slice(&plan.solids);
        self.trigger_entities.clear();
        self.trigger_entities.extend_from_slice(&plan.triggers);
        Ok(plan)
    }

    /// `buildSolidList` single-entry host application (TS
    /// `src/content/q3/presentation/prediction.ts` `buildSolidList`):
    /// clear both lists, select the next snapshot's rows when
    /// `use_next_snapshot` holds (otherwise the current snapshot's),
    /// then warm the lists via `apply_solid_list`. A missing selected
    /// snapshot propagates the `CG_BuildSolidList requires a snapshot`
    /// error with the lists left cleared, matching the TS clear-then-
    /// throw order.
    pub fn apply_solid_list_from_snapshots(
        &mut self,
        has_next: bool,
        next_teleport: bool,
        this_teleport: bool,
        next_rows: Option<&[SolidListRow]>,
        snap_rows: Option<&[SolidListRow]>,
    ) -> Result<SolidListPlan, String> {
        self.solid_entities.clear();
        self.trigger_entities.clear();
        let rows = if use_next_snapshot(has_next, next_teleport, this_teleport) {
            next_rows
        } else {
            snap_rows
        };
        self.apply_solid_list(rows)
    }

    /// `predictPlayerState` command-window consumption (`prediction.ts`):
    /// walks the 64-command CMD_BACKUP window through the host source,
    /// carries `self.command`, refreshes view angles under
    /// `pmove_fixed`, skips outside the state..latest server-time
    /// window, rounds fixed times under Q3 timing, and drives
    /// `host.move_player`. Returns whether any command moved (`moved`).
    pub fn consume_command_window<H: PredictionHost>(
        &mut self,
        host: &mut H,
        state_command_time: i32,
        trace_mask: i32,
    ) -> Result<bool, String> {
        let settings = host.settings();
        let current = host.commands().current_number();
        let latest = required_command(host.commands(), current)?;
        let msec = fixed_msec(&settings);
        let footsteps = no_footsteps(&settings);
        let ladders = ladders_enabled(&settings);
        let mut moved = false;
        for number in current.wrapping_sub(63)..=current {
            if let Some(command) = host.commands().read(number)? {
                self.command = command
            }
            if settings.pmove_fixed {
                host.update_view_angles(self.command.angles[1]);
            }
            if !in_command_window(
                self.command.server_time,
                state_command_time,
                latest.server_time,
            ) {
                continue;
            }
            self.original_server_time = self.command.server_time;
            if settings.pmove_fixed && host.command_timing() == CommandTiming::Q3 {
                self.command.server_time =
                    round_up_fixed_time(self.command.server_time, settings.pmove_msec);
            }
            host.move_player(
                self.command.forward,
                self.command.right,
                self.command.up,
                self.command.buttons,
                trace_mask,
                msec,
                footsteps,
                ladders,
                false,
            );
            moved = true;
        }
        Ok(moved)
    }

    /// Terminal leg of `predictPlayerState` after command
    /// consumption: the miss trailer, `transitionPlayerState`, and
    /// the `not moved` report. Returns the host transition result.
    pub fn finish_prediction<H: PredictionHost>(
        &self,
        host: &mut H,
        moved: bool,
        pm_flags: i32,
    ) -> bool {
        let settings = host.settings();
        if settings.show_miss > 1 {
            host.warn(&format!("[{} : {}] ", self.command.server_time, self.time));
        }
        let transitioned = host.transition_player_state(pm_flags);
        if !moved && settings.show_miss != 0 {
            host.warn("not moved\n");
        }
        transitioned
    }
}

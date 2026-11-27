// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 classic movement types.
//! Port of `src/movement/q2/types.ts`: movement-local
//! representations of source ABI fields.

/// Vec3 as a tuple.
pub type Vec3 = [f64; 3];

/// Movement entity (a trace hit that is not "none").
pub type MovementEntity = quake_contracts::scene_trace::TraceHit;

/// Source plane.
#[derive(Clone, Debug, PartialEq)]
pub struct CplaneT {
    pub normal: Vec3,
    pub dist: f64,
    pub kind: i32,
    pub signbits: i32,
}

impl Default for CplaneT {
    fn default() -> Self {
        Self {
            normal: [0.0, 0.0, 0.0],
            dist: 0.0,
            kind: 0,
            signbits: 0,
        }
    }
}

/// Surface info.
#[derive(Clone, Debug, PartialEq)]
pub struct CsurfaceT {
    pub name: String,
    pub flags: i32,
    pub value: i32,
    pub material: String,
}

/// Trace result for a hull sweep.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceT {
    pub all_solid: bool,
    pub start_solid: bool,
    pub fraction: f64,
    pub end_pos: Vec3,
    pub plane: CplaneT,
    pub surface: Option<CsurfaceT>,
    pub contents: i32,
    pub ent: Option<MovementEntity>,
    pub plane2: CplaneT,
    pub surface2: Option<CsurfaceT>,
    pub source: quake_contracts::scene_trace::TraceResult,
}

/// `pm_type` values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PmTypeT {
    Normal,
    Spectator,
    Dead,
    Gib,
    Freeze,
}

/// Classic pmove state.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicPmoveState {
    pub pm_type: PmTypeT,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub pm_flags: i32,
    pub pm_time: i32,
    pub gravity: f64,
    pub delta_angles: Vec3,
}

/// Classic command.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicCommand {
    pub msec: i32,
    pub angles: Vec3,
    pub forward_move: f64,
    pub side_move: f64,
    pub up_move: f64,
    pub buttons: i32,
    pub impulse: i32,
    pub light_level: i32,
}

/// `ClassicPmove` with host trace closures.
pub struct ClassicPmove<'a> {
    pub state: ClassicPmoveState,
    pub cmd: ClassicCommand,
    pub snapinitial: bool,
    pub num_touch: usize,
    pub touch_ents: Vec<MovementEntity>,
    pub touch_traces: Vec<TraceT>,
    pub viewangles: Vec3,
    pub viewheight: f64,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub ground_entity: Option<MovementEntity>,
    pub water_type: i32,
    pub water_level: i32,
    pub character_bounds: quake_contracts::math::Bounds,
    pub body_bounds: Option<quake_contracts::math::Bounds>,
    pub previous_bounds: Option<quake_contracts::math::Bounds>,
    pub trace: Box<dyn FnMut(Vec3, Vec3, Vec3, Vec3) -> TraceT + 'a>,
    pub pointcontents: Box<dyn Fn(Vec3) -> i32 + 'a>,
}

/// Default plane.
pub fn plane() -> CplaneT {
    CplaneT::default()
}

/// Index access with the source range check.
pub fn element<T>(values: &[T], index: usize) -> T
where
    T: Clone,
{
    values
        .get(index)
        .cloned()
        .unwrap_or_else(|| panic!("Quake II movement index {} outside {}", index, values.len()))
}

/// `PmConfigT` in `src/movement/q2/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PmConfigT {
    pub airaccel: f64,
    pub n64_physics: bool,
}

/// Default config.
pub const PM_CONFIG_DEFAULT: PmConfigT = PmConfigT {
    airaccel: 0.0,
    n64_physics: false,
};

/// `KexPmTypeT` in `src/movement/q2/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KexPmTypeT {
    Normal,
    Grapple,
    Noclip,
    Spectator,
    Dead,
    Gib,
    Freeze,
}

/// `WaterLevelT` in `src/movement/q2/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterLevelT {
    None,
    Feet,
    Waist,
    Under,
}

/// `KexPmoveT` in `src/movement/q2/types.ts`.
/// The host `trace`/`pointcontents` closures live with the caller.
pub struct KexPmoveT<'a> {
    pub state: KexPmoveState,
    pub cmd: KexPmoveCmd,
    pub snapinitial: bool,
    pub touch: TouchListT,
    pub viewangles: Vec3,
    pub mins: Vec3,
    pub maxs: Vec3,
    pub groundentity: Option<MovementEntity>,
    pub groundplane: CplaneT,
    pub watertype: i32,
    pub waterlevel: i32,
    pub player: Option<MovementEntity>,
    pub viewoffset: Vec3,
    pub screen_blend: [f64; 4],
    pub rdflags: i32,
    pub jump_sound: bool,
    pub step_clip: bool,
    pub impact_delta: f64,
    pub character_bounds: quake_contracts::math::Bounds,
    pub body_bounds: Option<quake_contracts::math::Bounds>,
    pub previous_bounds: Option<quake_contracts::math::Bounds>,
    pub trace: Box<dyn FnMut(Vec3, Vec3, Vec3, Vec3, Option<MovementEntity>, i32) -> TraceT + 'a>,
    pub clip: Box<dyn FnMut(Vec3, Vec3, Vec3, Vec3, i32) -> TraceT + 'a>,
    pub pointcontents: Box<dyn Fn(Vec3) -> i32 + 'a>,
}

impl KexPmoveT<'_> {
    /// Mask-taking trace (`KexPmoveT.trace` in `src/movement/q2/types.ts`:
    /// `trace(start, mins, maxs, end, pass, mask)`), called by the driver's
    /// `PM_Trace` with the computed contents mask and the pass entity
    /// (`src/movement/q2/rerelease.ts`). Forwards `pass` and `mask` to
    /// the host `trace` closure (`types.ts:78`).
    pub fn trace_with_mask(
        &mut self,
        start: Vec3,
        mins: Vec3,
        maxs: Vec3,
        end: Vec3,
        pass: Option<MovementEntity>,
        mask: i32,
    ) -> TraceT {
        (self.trace)(start, mins, maxs, end, pass, mask)
    }

    /// World-only clip with mask (`KexPmoveT.clip` in
    /// `src/movement/q2/types.ts`: `clip(start, mins, maxs, end, mask)`),
    /// called by the driver's `PM_Clip` (`src/movement/q2/rerelease.ts`);
    /// the TS host routes it through the scene trace with the world-only
    /// flag (`src/movement/q2/index.ts`). Forwards `mask` to the host
    /// `clip` closure (`types.ts:79`).
    pub fn clip(&mut self, start: Vec3, mins: Vec3, maxs: Vec3, end: Vec3, mask: i32) -> TraceT {
        (self.clip)(start, mins, maxs, end, mask)
    }
}

/// Touch list (`KexTouchListT`): num plus dedup traces.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TouchListT {
    pub num: usize,
    pub traces: Vec<TraceT>,
}

impl TouchListT {
    pub fn record(&mut self, trace: TraceT) {
        if self.num >= 32 {
            return;
        }
        if let Some(ent) = &trace.ent {
            if self
                .traces
                .iter()
                .any(|prior| prior.ent.as_ref() == Some(ent))
            {
                return;
            }
        }
        self.traces.push(trace);
        self.num += 1;
    }
}

/// `KexPmoveT` state.
#[derive(Clone, Debug, PartialEq)]
pub struct KexPmoveState {
    pub pm_type: KexPmTypeT,
    pub origin: Vec3,
    pub velocity: Vec3,
    pub pm_flags: i32,
    pub pm_time: i32,
    pub gravity: f64,
    pub delta_angles: Vec3,
    pub viewheight: f64,
}

/// `KexPmoveT` command.
#[derive(Clone, Debug, PartialEq)]
pub struct KexPmoveCmd {
    pub msec: i32,
    pub angles: Vec3,
    pub forwardmove: f64,
    pub sidemove: f64,
    pub buttons: i32,
    pub server_frame: i32,
}

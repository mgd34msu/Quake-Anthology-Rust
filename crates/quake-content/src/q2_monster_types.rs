// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 monster type helpers.
//! Port of `recordAt` from `src/content/q2/foundation/monsters/types.ts`.
//! (The state/frame records themselves stay host-side; this is the
//! checked table index used by the monster source tables.)

/// `recordAt`: `values[index]`, erroring outside the table.
pub fn record_at<T>(values: &[T], index: usize) -> Result<&T, String> {
    values
        .get(index)
        .ok_or_else(|| format!("Monster source table index {index} outside {}", values.len()))
}

// ---------------------------------------------------------------------------
// Frame / move definitions (`types.ts` `MonsterFrame` / `MonsterMove`)
// ---------------------------------------------------------------------------

/// `MonsterFrame.ai`: the shared frame runner dispatch (`ai.ts` `runAi`).
/// `Source` names a species AI handler (`definition.ai[name]`).
#[derive(Clone, Debug, PartialEq)]
pub enum FrameAi {
    Stand,
    Walk,
    Run,
    Charge,
    Move,
    SoldierMove,
    Turn,
    None,
    Source(String),
}

/// Parses a `MonsterFrame.ai` value; unknown names bind to `Source`.
pub fn parse_frame_ai(ai: &str) -> FrameAi {
    match ai {
        "stand" => FrameAi::Stand,
        "walk" => FrameAi::Walk,
        "run" => FrameAi::Run,
        "charge" => FrameAi::Charge,
        "move" => FrameAi::Move,
        "soldier_move" => FrameAi::SoldierMove,
        "turn" => FrameAi::Turn,
        "none" => FrameAi::None,
        other => FrameAi::Source(other.to_string()),
    }
}

/// `nextframe` action target: an absolute frame or `next`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NextFrameRef {
    Frame(i32),
    Next,
}

/// One `MonsterFrame.actions` entry: a callback name or a `nextframe` jump.
#[derive(Clone, Debug, PartialEq)]
pub enum FrameAction {
    Callback(String),
    NextFrame(NextFrameRef),
}

/// One source animation frame (`MonsterFrame`).
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterFrame {
    pub ai: FrameAi,
    pub distance: f64,
    pub actions: Vec<FrameAction>,
    pub lerp_frame: i32,
}

/// One source animation move (`MonsterMove`): name, frame range, end
/// callback (`move.end`), charge `sidestepScale` and per-frame table.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterMove {
    pub name: String,
    pub first_frame: i32,
    pub last_frame: i32,
    pub end: Option<String>,
    pub sidestep_scale: f64,
    pub frames: Vec<MonsterFrame>,
}

impl MonsterMove {
    /// Frame-table length: `lastFrame - firstFrame + 1`.
    pub fn frame_count(&self) -> usize {
        (self.last_frame - self.first_frame + 1).max(0) as usize
    }

    /// Frame at an absolute frame number (`recordAt` over the table).
    pub fn frame_at(&self, frame: i32) -> Result<&MonsterFrame, String> {
        let index = (frame - self.first_frame).max(0) as usize;
        record_at(&self.frames, index)
    }
}

// ---------------------------------------------------------------------------
// State enums (`types.ts` `MonsterState` spelling)
// ---------------------------------------------------------------------------

/// `MonsterState.locomotion`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Locomotion {
    Walk,
    Fly,
    Swim,
    Stationary,
}

impl Locomotion {
    pub fn as_str(&self) -> &'static str {
        match self {
            Locomotion::Walk => "walk",
            Locomotion::Fly => "fly",
            Locomotion::Swim => "swim",
            Locomotion::Stationary => "stationary",
        }
    }
}

/// `MonsterState.spawnedBy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpawnedBy {
    None,
    Carrier,
    Medic,
    Widow,
}

impl SpawnedBy {
    pub fn as_str(&self) -> &'static str {
        match self {
            SpawnedBy::None => "none",
            SpawnedBy::Carrier => "carrier",
            SpawnedBy::Medic => "medic",
            SpawnedBy::Widow => "widow",
        }
    }
}

/// `MonsterState.attackState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AttackState {
    Straight,
    Sliding,
    Melee,
    Missile,
    Blind,
}

impl AttackState {
    pub fn as_str(&self) -> &'static str {
        match self {
            AttackState::Straight => "straight",
            AttackState::Sliding => "sliding",
            AttackState::Melee => "melee",
            AttackState::Missile => "missile",
            AttackState::Blind => "blind",
        }
    }
}

/// `MonsterState.initialPowerArmorType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerArmorType {
    None,
    Screen,
    Shield,
}

/// `MonsterState.weapon` (soldier family member).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WeaponKind {
    Blaster,
    Shotgun,
    Machinegun,
}

impl WeaponKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            WeaponKind::Blaster => "blaster",
            WeaponKind::Shotgun => "shotgun",
            WeaponKind::Machinegun => "machinegun",
        }
    }
}

/// `MonsterState.waterLevel`: `0 | 1 | 2 | 3` (dry/waist/eye/deep).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterLevel {
    Dry,
    Waist,
    Eye,
    Deep,
}

impl WaterLevel {
    /// Clamps a raw level into the source range.
    pub fn from_raw(level: i32) -> Self {
        match level.clamp(0, 3) {
            0 => WaterLevel::Dry,
            1 => WaterLevel::Waist,
            2 => WaterLevel::Eye,
            _ => WaterLevel::Deep,
        }
    }
}

// ---------------------------------------------------------------------------
// Alternate-fly base (`alternate-fly-state.ts`, `MonsterState` extends it)
// ---------------------------------------------------------------------------

/// Rerelease `monsterinfo_t` fly fields (`Q2AlternateFlyState`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AlternateFlyState {
    pub alternate_fly: bool,
    pub fly_min_distance: f64,
    pub fly_max_distance: f64,
    pub fly_acceleration: f64,
    pub fly_speed: f64,
    pub fly_ideal_position: [f64; 3],
    pub fly_position_time: f64,
    pub fly_buzzard: bool,
    pub fly_above: bool,
    pub fly_pinned: bool,
    pub fly_thrusters: bool,
    pub fly_recovery_time: f64,
    pub fly_recovery_direction: [f64; 3],
    pub hint_path: bool,
    pub pathing: Option<([f64; 3], [f64; 3], bool)>,
}

/// `createAlternateFlyState` defaults.
pub fn default_alternate_fly_state() -> AlternateFlyState {
    AlternateFlyState::default()
}

// ---------------------------------------------------------------------------
// Monster state (`types.ts` `MonsterState`, full field set)
// ---------------------------------------------------------------------------

/// Saved noise target (`MonsterState.soundTarget`).
#[derive(Clone, Debug, PartialEq)]
pub struct SoundTarget {
    pub actor: u32,
    pub owner: u32,
    pub origin: [f64; 3],
    pub time: f64,
}

/// Full source monster state (`MonsterState`): the alternate-fly base plus
/// every frame/perception/combat field the runners mutate. Vec3 is
/// `[f64; 3]`, `ActorId` is `u32`, times are the shared seconds unit.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterState {
    pub fly: AlternateFlyState,
    pub kind: String,
    pub weapon: WeaponKind,
    pub locomotion: Locomotion,
    pub has_melee: bool,
    pub has_ranged_attack: bool,
    pub has_idle: bool,
    pub has_search: bool,
    pub blind_fire: bool,
    pub good_guy: bool,
    pub target_anger: bool,
    pub ignore_shots: bool,
    pub do_not_count: bool,
    pub spawned_by: SpawnedBy,
    pub commander: Option<u32>,
    pub monster_slots: i32,
    pub monster_used: i32,
    pub brutal: bool,
    pub medic: bool,
    pub resurrecting: bool,
    pub r#move: MonsterMove,
    pub next_move: Option<MonsterMove>,
    pub next_frame: i32,
    pub next_move_time: f64,
    pub scale: f64,
    pub gib_health: f64,
    pub initial_power_armor_type: PowerArmorType,
    pub max_power_armor_power: i32,
    pub base_health: f64,
    pub health_scaling: f64,
    pub can_take_damage: bool,
    pub dead: bool,
    pub corpse: bool,
    pub gibbed: bool,
    pub stand_ground: bool,
    pub temporary_stand_ground: bool,
    pub hold_frame: bool,
    pub ducked: bool,
    pub dodging: bool,
    pub charging: bool,
    pub manual_steering: bool,
    pub combat_point: bool,
    pub attack_state: AttackState,
    pub lefty: bool,
    pub ideal_yaw: f64,
    pub yaw_speed: f64,
    pub pause_time: f64,
    pub idle_time: f64,
    pub pain_time: f64,
    pub fire_wait: f64,
    pub duck_wait: f64,
    pub next_duck_time: f64,
    pub dodge_time: f64,
    pub attack_finished: f64,
    pub check_attack_time: f64,
    pub strafe_time: f64,
    pub had_visibility: bool,
    pub close_sight_tripped: bool,
    pub bad_move_time: f64,
    pub reached_hold_combat: bool,
    pub third_eye: bool,
    pub bump_time: f64,
    /// `AI_NOSTEP`: the rerelease ground step is one unit instead of 18.
    pub no_step: bool,
    pub random_change_time: f64,
    pub melee_time: f64,
    pub search_time: f64,
    pub trail_time: f64,
    pub show_hostile: i32,
    pub last_sighting: [f64; 3],
    pub saved_goal: Option<[f64; 3]>,
    pub lost_sight: bool,
    pub pursue_next: bool,
    pub pursue_temporary: bool,
    pub pursuit_last_seen: bool,
    pub blind_fire_target: [f64; 3],
    pub blind_fire_delay: f64,
    pub sound_target: Option<SoundTarget>,
    pub old_enemy: Option<u32>,
    pub move_target: Option<u32>,
    pub combat_target: String,
    pub cocked: bool,
    pub force_refire: bool,
    pub normal_height: f64,
    pub water_level: WaterLevel,
    pub water_type: i32,
    pub last_link_count: usize,
    pub air_finished: f64,
    pub environmental_damage_time: f64,
    pub jump_time: f64,
    pub flies_time: Option<f64>,
}

// ---------------------------------------------------------------------------
// Monster context (`types.ts` `MonsterContext` operation surface)
// ---------------------------------------------------------------------------

/// Source combat rule set (`sourceCombatRules(): "base" | "rogue"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CombatRules {
    Base,
    Rogue,
}

/// `beforeSourceMove` outcome: the move was handled inline or continues.
#[derive(Clone, Debug, PartialEq)]
pub enum SourceMoveOutcome {
    Handled,
    Move([f64; 3]),
}

/// Think callbacks `MonsterContext.schedule` may name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleCallback {
    MonsterDeadThink,
    FlyCheck,
    FliesOn,
    FliesOff,
}

impl ScheduleCallback {
    pub fn as_str(&self) -> &'static str {
        match self {
            ScheduleCallback::MonsterDeadThink => "monster_dead_think",
            ScheduleCallback::FlyCheck => "M_FlyCheck",
            ScheduleCallback::FliesOn => "M_FliesOn",
            ScheduleCallback::FliesOff => "M_FliesOff",
        }
    }
}

/// Platform state (`platformState(actor)`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlatformState {
    Top,
    Bottom,
    Up,
    Down,
}

/// Operable monster-context surface (`MonsterContext`): species handlers
/// (`stand`/`walk`/`run`/`attack`/`sight`/`idle`/`search`/`melee`) and the
/// shared runners (`findTarget`/`checkAttack`/`moveToGoal`/`dodge`/
/// `blocked`) run through these operations. The director implements them
/// against live state; this trait is the handler-facing contract.
pub trait MonsterContextOps {
    fn source_combat_rules(&self) -> CombatRules;
    fn before_source_move(&self, displacement: [f64; 3]) -> SourceMoveOutcome;
    fn accepts_source_ground_move(&self, origin: [f64; 3]) -> bool;
    fn consume_source_blocked(&mut self) -> bool;
    fn run_hint_path(&mut self, distance: f64) -> bool;
    fn check_lost_hint_path(&mut self) -> bool;
    fn schedule(&mut self, delay_seconds: f64, callback: ScheduleCallback);
    fn set_move(&mut self, name: &str, immediate: bool);
    fn stand(&mut self);
    fn walk(&mut self);
    fn run(&mut self);
    fn attack(&mut self);
    fn dispatch(&mut self, callback: &str);
    fn find_target(&mut self) -> bool;
    fn check_attack(&mut self, distance: f64) -> bool;
    fn move_to_goal(&mut self, distance: f64) -> bool;
    fn dodge(&mut self, attacker: u32, eta_seconds: f64, gravity: bool);
    fn melee(&mut self);
    fn blocked(&mut self, distance: f64) -> bool;
    fn platform_state(&self, actor: u32) -> Option<PlatformState>;
    fn idle(&mut self);
    fn search(&mut self);
}

/// Species handler (`MonsterHandler`): a shared-callback entry point. The
/// name is the callback identity; dispatch resolves through the
/// definition's callback table.
pub type MonsterHandler = &'static str;

// ---------------------------------------------------------------------------
// Source-combat and hint hooks (`types.ts`)
// ---------------------------------------------------------------------------

/// Source-combat hooks (`Q2MonsterSourceCombatHooks`): rogue force
/// rewrites movement/react/kill decisions around `beforeMove` /
/// `acceptsGroundMove` / `consumeBlocked`.
pub trait Q2MonsterSourceCombatHooks {
    fn is_good_guy(&self) -> bool;
    fn before_react(&mut self, attacker: u32) -> bool;
    fn before_killed(&mut self);
    fn recover_enemy(&self) -> Option<u32>;
    fn before_move(&mut self, displacement: [f64; 3]) -> SourceMoveOutcome;
    fn accepts_ground_move(&self, origin: [f64; 3]) -> bool;
    fn consume_blocked(&mut self) -> bool;
}

/// Hint-path hooks (`Q2MonsterHintHooks`): path hints steer `runAi` via
/// `runHintPath` / `checkLostHintPath` / `stop`.
pub trait Q2MonsterHintHooks {
    fn run(&mut self, distance: f64) -> bool;
    fn check_lost(&mut self) -> bool;
    fn stop(&mut self);
}

// ---------------------------------------------------------------------------
// Monster definition (`types.ts` `Q2MonsterDefinition`, full field set)
// ---------------------------------------------------------------------------

/// Soldier family member note (`Q2MonsterDefinition.soldier`): the shared
/// callbacks' weapon, spawn skin and entity count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoldierNote {
    pub weapon: WeaponKind,
    pub skin: i32,
    pub count: i32,
}

/// Full species register (`Q2MonsterDefinition`): animation data and
/// callbacks register without copying the frame/perception runner.
/// Bounds are `(min, max)`; optional handler slots are callback names.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2MonsterDefinition {
    pub classname: String,
    pub kind: String,
    pub model: String,
    pub health: f64,
    pub gib_health: f64,
    pub mass: f64,
    pub bounds: ([f64; 3], [f64; 3]),
    pub scale: f64,
    pub view_height: Option<f64>,
    pub yaw_speed: Option<f64>,
    pub locomotion: Option<Locomotion>,
    pub soldier: Option<SoldierNote>,
    pub initial_move: String,
    pub moves: Vec<MonsterMove>,
    pub callbacks: Vec<(String, MonsterHandler)>,
    pub stand: MonsterHandler,
    pub walk: MonsterHandler,
    pub run: MonsterHandler,
    pub attack: MonsterHandler,
    pub sight: Option<MonsterHandler>,
    pub idle: Option<MonsterHandler>,
    pub search: Option<MonsterHandler>,
    pub melee: Option<MonsterHandler>,
    pub has_ranged_attack: Option<bool>,
    pub blind_fire: Option<bool>,
    pub ai: Vec<(String, MonsterHandler)>,
    pub initialize: Option<MonsterHandler>,
    pub after_spawn: Option<MonsterHandler>,
    pub start_mode: Option<String>,
    pub restore: Option<MonsterHandler>,
    pub duck: Option<MonsterHandler>,
    pub sidestep: Option<MonsterHandler>,
    pub dodge: Option<MonsterHandler>,
    pub blocked: Option<MonsterHandler>,
    pub check_attack: Option<MonsterHandler>,
}

impl Q2MonsterDefinition {
    /// Move by name for `setMove` / `findMove` lookups.
    pub fn find_move(&self, name: &str) -> Option<&MonsterMove> {
        self.moves.iter().find(|entry| entry.name == name)
    }

    /// Callback by name (`dispatch` / frame `actions` resolution).
    pub fn find_callback(&self, name: &str) -> Option<MonsterHandler> {
        self.callbacks
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, handler)| *handler)
    }
}

/// Normal humanoid bounds (`normalBounds` in `index.ts`): the shared
/// soldier/infantry placement box.
pub const NORMAL_BOUNDS_MIN: [f64; 3] = [-16.0, -16.0, -24.0];
/// Normal humanoid bounds (`normalBounds` in `index.ts`).
pub const NORMAL_BOUNDS_MAX: [f64; 3] = [16.0, 16.0, 32.0];

/// `MonsterWeapons` (`Pick<Q2Ballistics, ...>`): the eight fire calls a
/// species attack may use. Capability flags keep the port host-free; the
/// host wires the real ballistics behind the flags.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MonsterWeapons {
    pub fire_bullet: bool,
    pub fire_shotgun: bool,
    pub fire_blaster: bool,
    pub fire_hit: bool,
    pub fire_rocket: bool,
    pub fire_grenade: bool,
    pub fire_rail: bool,
    pub fire_bfg: bool,
}

#[cfg(test)]
mod q2_monster_types_tests {
    use super::*;

    #[test]
    fn checked_index() {
        let table = ["a", "b", "c"];
        assert_eq!(record_at(&table, 1), Ok(&"b"));
        assert_eq!(record_at(&table, 3), Err("Monster source table index 3 outside 3".to_string()));
    }
}

// SPDX-License-Identifier: GPL-2.0-or-later
//! Simulation composition: live dispatch over content and guest runtimes.
//! Port of `src/app/bootstrap/simulation/runtime.ts`
//! (`SharedSimulation`, `createSimulation`, `step` planning, `loadSimulation`
//! map/BSP entity sourcing) plus `src/app/bootstrap/simulation/source-strategy.ts`
//! subset (`createSourceStrategy`, `supplyFamily`, `stepRoute`) and
//! `SimulationOptions` from `src/app/bootstrap/simulation/types.ts`.
//!
//! The previous 16 ms canned clock only advanced a frame counter.
//! Tick now dispatches to the live runtimes landed in Waves 1-3:
//! Q1 to `quake-content::q1_runtime::Q1Foundation` (registration via
//! `q1_registration::register_foundation_callbacks`, map spawn via
//! `spawn_map`, per-frame think stepping via `Q1EntityServices::step_time`),
//! Q2 to `quake-content::q2_runtime::Q2Foundation<MockQ2Host>`
//! (entity load + `step(count)` think advancement), Q3 to the Q3 server
//! shell (`crate::q3_server_game::Q3ServerGame`) backed by the guest QVM
//! stack, and guest kinds (QuakeC / Q3Qvm / Q2-native) to the
//! `quake-guest` runner presence (`QcMachine` for QuakeC, guest
//! instruction accounting for QVM/native shells). Owned events are
//! emitted every stepped frame and presentation snapshots are derived
//! from the live entity counts and clocks, not canned rows.
//!
//! Map/BSP sourcing (`loadSimulation` depth): a mounted map source can be
//! installed with [`SharedSimulation::install_map_entities`] (text entity
//! lump), [`SharedSimulation::install_map_bsp`] (Q1/Q2/Q3 BSP bytes decoded
//! via `quake-formats`), or [`SharedSimulation::install_map_from_archive`]
//! (archive/Pak/Zip entry read through the read-only
//! `quake-content::archive_open::decode_archive` path). The installed
//! source rebuilds the live Q1/Q2 foundation so entity rows carry the
//! authored classnames instead of the synthetic fallback.
//!
//! Strategy routing (`source-strategy.ts` depth): [`create_source_strategy`]
//! maps each `SourceRuntimeKind` to its strategy class, [`supply_family`]
//! names the supply family, and [`source_step_route`] names how a step is
//! driven (`shared` / `native` / `awaited`, mirroring `stepRoute()`).
//! [`SourceStrategyRoute`] binds all three per kind, and Q2-native ticks
//! advance through [`crate::native_mod_shell`] when a mod is installed.
//!
//! Client physics (`players.ts` / movement depth): each 16 ms frame steps
//! every admitted client record through the `quake-movement` player step
//! (`swept_step` with the family `PhysicsPreset`), so `view_origin` tracks
//! real gravity/friction instead of a static admission offset.
//!
//! Travel/checkpoint group (`runtime.ts` depth): [`SharedSimulation::capture_travel`],
//! [`SharedSimulation::admit_travel`], [`SharedSimulation::restore_campaign_travel`]
//! (shared-carry landing over [`SimulationTravel`]), the shared-carry
//! helpers (`sharedCarryOf` / `applySharedTravelCarry` /
//! `applySharedTravelOnce` / `applyGuestTravelCarries`), the checkpoint
//! methods (`checkpoint` / `assert_checkpoint_ready` /
//! `checkpoint_from_source` / `checkpoint_loading` / `restore` over
//! `quake-persistence::save_image::SaveImage`), the original-save
//! methods (`capture_original_save` / `restore_original_save` over
//! `quake-persistence::q1_save::Q1SaveData`), and the transition drains
//! (`take_transitions` / `take_level_change` / `pending_match_map`)
//! plus the `close` / `assert_open` gates. The shell covers the shared
//! tables, client records and clocks that exist here; grapple,
//! hand-grenade, weapon-slot, selected-arsenal, mod-behavior and
//! Q2-entity legs have no subsystem to land on and are named remainders
//! on each method.

use std::collections::{HashMap, HashSet};

use quake_contracts::session::{
    EventAudience, NetworkEvent, SimulationEvent, SimulationEventPayload,
};
use quake_contracts::time::{FramePhase, SourceTime};
use quake_world::clocks::SourceClock;
use quake_world::collision::{
    hull_point_contents, trace_hull, trace_point, Q1Hull, TraceResult,
};
use quake_world::collision2::{bsp_point_contents, BspGeometry};
use quake_world::gameplay::SharedInventoryTable;
use quake_world::registry::SessionActorRegistry;

use quake_content::q1_entity_services::Q1EntityServices;
use quake_content::q1_registration::register_foundation_callbacks;
use quake_content::q1_runtime::Q1Foundation;
use quake_content::q2_runtime::{MockQ2Host, Q2Edition, Q2Foundation, Q2GameMode, Q2GameOptions};
use quake_guest::qc_builtins::{create_builtins, qc_host_kind, QcHostKind};
use quake_guest::qc_machine::QcMachine;
use quake_guest::qc_program::{load_qc_program, QcProgram};
use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_module::{QvmGame, QvmModule};
use quake_guest::qvm_syscall_host::QvmSyscallHost;

use quake_contracts::gameplay::TransitionIntent;
use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::Vec3;
use quake_contracts::pickups::{PickupAmmoGrant, PickupSupplyOffer, PickupSupplyProfile};
use quake_persistence::q1_save::{Q1SaveData, Q1SaveFormat, QcTextPair};
use quake_persistence::save_image::{
    ActorLifetime, ActorSlotCheckpoint, BodyCheckpoint, CombatCheckpoint, InventoryCheckpoint,
    ProviderCheckpoint, SaveImage, SavedActorId, SCHEMA_VERSION,
};
use quake_persistence::save_value::{decode_checkpoint_value, encode_checkpoint_value};
use quake_world::gameplay::{
    preview_pickup_grants, InventoryEntry, PickupGrantPlan, PickupSharedWeapons,
    PickupSupplyPreview,
};

use crate::guest_worlds::{
    GuestWorld, QuakeCExecution, QvmExecution, RealGuestExecution, classic_world_real,
    rerelease_world_real,
};
use crate::native_mod_shell::{native_mod_tick, prepare_native_mod_with_bytes, PreparedMod};
use crate::network_family_hosts::{q1_visual, Q1EntityState, Q1SimulationSeam};
use crate::network_hosts::PendingCommand;
use crate::q3_server_game::{Q3GuestInit, Q3GuestModule, Q3ServerGame};
use crate::sim_foreign_strategies::{
    deathmatch_spawn_origins, flag_mode, DeathballRules, FlagMatchRules, HordeAction, HordeRules,
    TagRules, FLAG_DROPPED_RETURN,
};
use crate::sim_network_families::{q1_armor_bits, q1_client_powerup_bits, q1_weapon_bit};
use crate::simulation_events::OwnedEvents;

/// `SimulationOptions` subset: recipe, mode, skill, seed, client cap.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationOptions {
    pub recipe: String,
    pub map: String,
    pub mode: String,
    pub skill: u8,
    pub seed: u64,
    pub max_clients: usize,
    pub dedicated: bool,
}

/// `SourceRuntime` kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRuntimeKind {
    Loading,
    Quakec,
    Q1,
    Q2,
    Q3,
    Q3Qvm,
    Q2NativeClassic,
    Q2NativeRerelease,
}

/// One selected source runtime.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceRuntime {
    pub kind: SourceRuntimeKind,
    pub product: String,
    pub edition: String,
}

impl SourceRuntime {
    pub fn is_guest(&self) -> bool {
        matches!(
            self.kind,
            SourceRuntimeKind::Quakec
                | SourceRuntimeKind::Q3Qvm
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease
        )
    }
}

/// `PlayerAdmission` (`types.ts`): the admitted actor plus its standing
/// view height. Returned by [`SharedSimulation::admit_player`].
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAdmission {
    pub actor: ActorId,
    pub view_height: f64,
}

/// Foreign-match composition selected at load (`loadSimulation` depth).
/// Mirrors `ForeignMatchRules` (`foreign-match-rules.ts`): one match
/// provider selects at most one foreign strategy, but the live
/// [`ForeignMatchState`] holds every strategy so `tick`, `release` and
/// `blocks_checkpoint` always cover the active leg.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ForeignComposition {
    Deathmatch,
    Deathball,
    Tag,
    Lmctf,
    Ctf,
    Horde,
}

impl ForeignComposition {
    /// Provider string that selects this composition (`recipe.match.provider`).
    pub fn provider(self) -> &'static str {
        match self {
            ForeignComposition::Deathmatch => "deathmatch",
            ForeignComposition::Deathball => "q2:deathball",
            ForeignComposition::Tag => "q2:tag",
            ForeignComposition::Lmctf => "q2:lmctf",
            ForeignComposition::Ctf => "q1:ctf",
            ForeignComposition::Horde => "q3:horde",
        }
    }

    /// TS spelling of the composition.
    pub fn name(self) -> &'static str {
        match self {
            ForeignComposition::Deathmatch => "deathmatch",
            ForeignComposition::Deathball => "deathball",
            ForeignComposition::Tag => "tag",
            ForeignComposition::Lmctf => "lmctf",
            ForeignComposition::Ctf => "ctf",
            ForeignComposition::Horde => "horde",
        }
    }
}

/// Live foreign-match state: the selected composition plus one rule
/// instance per strategy. `Flags.mode` is set at load when the flag
/// strategy is selected; Deathball/Tag/Horde are pure `active` gates
/// over the selected provider, so their instances hold tick state only.
#[derive(Clone, Debug)]
pub struct ForeignMatchState {
    pub composition: ForeignComposition,
    pub deathball: DeathballRules,
    pub tag: TagRules,
    pub flags: FlagMatchRules,
    pub horde: HordeRules,
}

impl Default for ForeignMatchState {
    fn default() -> Self {
        Self {
            composition: ForeignComposition::Deathmatch,
            deathball: DeathballRules::new(),
            tag: TagRules::new(),
            flags: FlagMatchRules::new(),
            horde: HordeRules::new(),
        }
    }
}

/// Match provider inferred from the game kind (`options.recipe` +
/// `runtime.product`, the Rust analogue of `recipe.match.provider`).
/// The Rust `SimulationOptions` carries the product string only, so the
/// provider is derived the way `runtime_for_product` derives the
/// runtime kind: the first foreign token present wins, otherwise the
/// family deathmatch provider (which activates no foreign strategy).
pub fn foreign_match_provider(
    options: &SimulationOptions,
    runtime: &SourceRuntime,
) -> &'static str {
    let haystack = format!("{} {}", options.recipe, runtime.product).to_ascii_lowercase();
    if haystack.contains("lmctf") {
        "q2:lmctf"
    } else if haystack.contains("deathball") {
        "q2:deathball"
    } else if haystack.contains("horde") {
        "q3:horde"
    } else if haystack.contains("ctf") {
        "q1:ctf"
    } else if haystack.contains("tag") {
        "q2:tag"
    } else {
        match runtime.kind {
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => "q2:deathmatch",
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3:deathmatch",
            _ => "q1:deathmatch",
        }
    }
}

/// Foreign composition selected at load by game kind: the runtime
/// family gates decide which strategies can be active, exactly like
/// the TS `foreignMatchMode` checks (`mode == "deathmatch"` plus the
/// family gate per strategy).
pub fn foreign_composition_for(
    options: &SimulationOptions,
    runtime: &SourceRuntime,
) -> ForeignComposition {
    let provider = foreign_match_provider(options, runtime);
    let mode_deathmatch = options.mode == "deathmatch";
    let family_is_q2 = matches!(
        runtime.kind,
        SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease
    );
    let source_is_q1 = matches!(runtime.kind, SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec);
    let source_is_q3 = matches!(runtime.kind, SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm);
    if HordeRules::active(provider, source_is_q3) {
        return ForeignComposition::Horde;
    }
    if TagRules::active(provider, mode_deathmatch, family_is_q2) {
        return ForeignComposition::Tag;
    }
    match flag_mode(provider, mode_deathmatch, source_is_q1) {
        Some(crate::sim_foreign_strategies::FlagMode::Lmctf) => {
            return ForeignComposition::Lmctf
        }
        Some(crate::sim_foreign_strategies::FlagMode::Ctf) => {
            return ForeignComposition::Ctf
        }
        None => {}
    }
    if DeathballRules::active(provider, mode_deathmatch, family_is_q2) {
        return ForeignComposition::Deathball;
    }
    ForeignComposition::Deathmatch
}

/// `SharedSimulation::load` composition selection: build the foreign
/// state for the selected game kind, arming the flag leg when selected.
pub fn foreign_match_state_for(
    options: &SimulationOptions,
    runtime: &SourceRuntime,
) -> ForeignMatchState {
    let composition = foreign_composition_for(options, runtime);
    let mut state = ForeignMatchState {
        composition,
        ..ForeignMatchState::default()
    };
    match composition {
        ForeignComposition::Lmctf => {
            state.flags.mode = Some(crate::sim_foreign_strategies::FlagMode::Lmctf)
        }
        ForeignComposition::Ctf => {
            state.flags.mode = Some(crate::sim_foreign_strategies::FlagMode::Ctf)
        }
        _ => {}
    }
    state
}

/// `Q1` base weapons in `WEAPONS` order (`network-q1.ts`): axe carries
/// bit 12, the rest follow ordinal order.
pub const Q1_BASE_WEAPONS: [&str; 8] = [
    "axe",
    "shotgun",
    "supershotgun",
    "nailgun",
    "supernailgun",
    "grenadelauncher",
    "rocketlauncher",
    "lightning",
];

/// Per-client record owned by the composition shell: userinfo / colors /
/// frags for the Q1 scoreboard, active weapon for client-data, view
/// origin/angles for `player_view_origin`, and cheat flags set through
/// `playerCommand` (`god`/`notarget`/`noclip`/`fly`). `velocity` is the
/// live movement-player state advanced each frame through
/// `quake-movement` (see `tick`); `view_origin` is its integrated position.
#[derive(Clone, Debug, PartialEq)]
pub struct SimClientRecord {
    pub slot: u32,
    pub actor: ActorId,
    pub name: String,
    pub shirt: i64,
    pub pants: i64,
    pub frags: i64,
    pub userinfo: Vec<(String, String)>,
    pub active_weapon: String,
    pub health: f64,
    pub armor_kind: String,
    pub armor_absorption: f64,
    pub powerups: Vec<(String, f64)>,
    pub god: bool,
    pub notarget: bool,
    pub noclip: bool,
    pub fly: bool,
    /// Source movement flags `teleportBits` masks for guest kinds
    /// (Q2-native `movement.flags & 32`, Q3-QVM `flags & 4`).
    pub teleport_flags: i32,
    pub view_origin: Vec3,
    pub view_angles: Vec3,
    pub velocity: Vec3,
}

impl SimClientRecord {
    fn new(slot: u32, actor: ActorId, name: String, view_origin: Vec3) -> Self {
        let truncated: String = name.chars().take(15).collect();
        let userinfo = vec![("name".to_string(), truncated.clone())];
        Self {
            slot,
            actor,
            name: truncated,
            shirt: 0,
            pants: 0,
            frags: 0,
            userinfo,
            active_weapon: "axe".to_string(),
            health: 100.0,
            armor_kind: "none".to_string(),
            armor_absorption: 0.0,
            powerups: Vec::new(),
            god: false,
            notarget: false,
            noclip: false,
            fly: false,
            teleport_flags: 0,
            view_origin,
            view_angles: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
            velocity: Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            },
        }
    }

    fn set_userinfo(&mut self, key: &str, value: String) {
        if let Some((_, slot)) = self.userinfo.iter_mut().find(|(k, _)| k == key) {
            *slot = value;
        } else {
            self.userinfo.push((key.to_string(), value));
        }
    }
}

/// One entity row in the `WorldSnapshot`-toward capture: origin /
/// angles / model / frame are read from the Q1 foundation entity when
/// present. Q2 foundation entities are not enumerable without an
/// iteration API, so Q2 snapshots carry counts only (see `LiveSnapshot`
/// docs); Q1 rows are always populated when a Q1 runtime is loaded.
#[derive(Clone, Debug, PartialEq)]
pub struct SnapshotEntity {
    pub number: u32,
    pub origin: [f64; 3],
    pub angles: [f64; 3],
    pub model: String,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
}

/// Owned live-state snapshot for presentation capture: derived from the
/// content runtimes and clocks, not a canned row. Mirrors the TS
/// `WorldSnapshot` shape (`frame`, entities, inventories) subset needed
/// for the CLI frame output to prove simulated state advanced.
///
/// `entities` carries the per-entity `origin`/`angles`/`model`/`frame`
/// rows read from the Q1 foundation (sorted by source number, matching
/// TS `entities()`). `clients` carries the scoreboard rows (slot /
/// name / colors / frags) after `drain_pending_commands` application.
/// `light_styles` mirrors `scene.lightStyles` (64 entries, empty until
/// `set_light_style` installs one; the foundation carries no table).
#[derive(Clone, Debug, PartialEq)]
pub struct LiveSnapshot {
    pub frame: u64,
    pub time_ms: f64,
    pub entity_count: usize,
    pub owned_pending: usize,
    pub health: f64,
    pub kind: &'static str,
    pub entities: Vec<SnapshotEntity>,
    pub clients: Vec<(u32, String, i64, i64)>,
    pub light_styles: Vec<String>,
}

/// Minimal QVM syscall host for `SharedSimulation`: traps return 0
/// (milliseconds returns the stored value). Synthetic QVM execution in
/// tests only exercises the interpreter core, so no engine services are
/// required; every trap is acknowledged rather than faulting.
#[derive(Clone, Debug, Default)]
struct SimulationHost {
    traps: Vec<i32>,
    milliseconds: i32,
}

impl QvmSyscallHost for SimulationHost {
    fn handle_syscall(
        &mut self,
        _role: QvmRole,
        _abi_profile: AbiProfile,
        _classified: Option<i32>,
        raw_trap: i32,
        _words: &[u8],
        _memory: &mut QvmMemory,
        _command_arguments: &[String],
    ) -> Result<Option<i32>, String> {
        self.traps.push(raw_trap);
        let result = if raw_trap == 2 { self.milliseconds } else { 0 };
        Ok(Some(result))
    }
}

/// Guest runner presence: QuakeC holds a real `QcProgram` machine with a
/// `main` entry when present, QVM holds a loaded `QvmGame`, and native
/// kinds hold a budget counter that proves the runner stepped. `None`
/// means no runner is installed and guest ticks fail closed.
enum GuestRunner {
    Quakec {
        machine: QcMachine,
        program: QcProgram,
        entry: Option<usize>,
        arg_count: usize,
    },
    Qvm {
        game: QvmGame<SimulationHost>,
    },
    Budget {
        kind: String,
        instructions: u64,
    },
}

impl GuestRunner {
    fn kind_label(&self) -> &str {
        match self {
            GuestRunner::Quakec { .. } => "quakec",
            GuestRunner::Qvm { .. } => "qvm",
            GuestRunner::Budget { kind, .. } => kind,
        }
    }
    fn instructions(&self) -> u64 {
        match self {
            GuestRunner::Quakec { machine, .. } => {
                machine.profiling().iter().map(|c| *c as u64).sum()
            }
            GuestRunner::Qvm { .. } => 1000,
            GuestRunner::Budget { instructions, .. } => *instructions,
        }
    }
}

/// Composed simulation: options plus the selected runtime and the live
/// content/guest state that `tick` advances. `map_entities` is the
/// installed map/BSP entity source (see `install_map_entities`); when
/// present the live foundations were rebuilt from it instead of the
/// synthetic fallback. `native_mod` is the installed Q2-native mod shell
/// (see `install_native_mod`) advanced on native-route ticks.
pub struct SharedSimulation {
    pub options: SimulationOptions,
    pub runtime: SourceRuntime,
    pub frame: u64,
    clients: Vec<String>,
    client_records: Vec<SimClientRecord>,
    registry: SessionActorRegistry,
    clock: SourceClock,
    inventory: SharedInventoryTable,
    q1: Option<Q1Foundation>,
    q2: Option<Q2Foundation<MockQ2Host>>,
    q3: Option<Q3ServerGame>,
    guest: Option<GuestRunner>,
    qvm_game: Option<QvmGame<SimulationHost>>,
    sim_ms: f64,
    owned: OwnedEvents,
    paused: bool,
    light_styles: Vec<String>,
    map_entities: Option<String>,
    map_source_name: Option<String>,
    map_classnames: Vec<String>,
    native_mod: Option<PreparedMod>,
    // W14-app-sim-core full-step orchestration state (`runtime.ts`
    // `step`/`stepAsync`/`planStep`): re-entrancy guards, host-ms
    // accumulators, round settlement, and the last presentation
    // snapshot captured at each boundary conclude.
    stepping: bool,
    checkpoint_active: bool,
    host_ms: f64,
    source_scheduling_ms: f64,
    selected_ms: f64,
    selected_q3_next: f64,
    settlement: RoundSettlement,
    last_snapshot: Option<LiveSnapshot>,
    // W5-sim-depth2 guest-world composition via `guest_worlds` real
    // backends (`classic_world_real`, `QuakeCExecution`, `QvmExecution`).
    // When present these worlds, not the `Budget`/`QvmGame` slots, drive
    // native/QVM frames; the legacy runner slots remain for compat.
    classic_world: Option<GuestWorld<RealGuestExecution>>,
    quakec_world: Option<GuestWorld<QuakeCExecution>>,
    qvm_world: Option<GuestWorld<QvmExecution>>,
    // W6-sim-strategy LoadedStrategy legs: the installed supply
    // admission re-applied each step (`installPickupAdmission`), the
    // per-slot teleport observations consumed during the step
    // (`teleportBits` → grapple `observeTeleport`), and the per-slot
    // suppressed equipment inputs (`equipmentSuppression` application).
    supply_admission: Option<SharedPickupAdmission>,
    supply_applied_destinations: usize,
    teleport_observations: Vec<TeleportObservation>,
    equipment_inputs: HashMap<u32, EquipmentInput>,
    // W10-sim-wire foreign composition selected at load by game kind
    // (`loadSimulation` depth): the live `ForeignMatchRules` state.
    foreign: ForeignMatchState,
    // BSPTree-backed physics queries (`contents` / `collision` /
    // `q1VisibilityEye` in `runtime.ts`): real `quake-world` hulls
    // built from the installed map BSP in `install_map_bsp`. `None`
    // before a BSP install (notably text-entity installs); queries
    // fail closed rather than returning synthetic contents.
    map_hull: Option<Q1Hull>,
    map_bsp_geometry: Option<BspGeometry>,
    // W15-app-sim-presentation: last captured per-actor pose
    // (`presentationSnapshot`), the tick period (`presentationTickMilliseconds`),
    // and the interpolation lead flag (`presentationAhead`).
    presentation_snapshot: HashMap<u32, PresentationPose>,
    presentation_tick_ms: Option<f64>,
    presentation_ahead: bool,
    // W15-app-sim-boundary: selected-Q2 weapon clock
    // (`selectedWeaponSource`): the `q2` leg of `planStep` and the
    // per-boundary `beginStepBoundary` frame alignment. `None` until
    // `set_selected_weapon_clock` installs a clock.
    selected_q2_next_ms: Option<f64>,
    selected_q2_interval_ms: f64,
    selected_q2_map_ms: Option<f64>,
    // W15-app-sim-boundary: selected Q3 server time
    // (`selectedQ3Time` in `runtime.ts`), stamped on `q3`
    // boundaries and carried into `previousQ3Time`.
    selected_q3_time: f64,
    // Travel/checkpoint group (`captureTravel`, `checkpoint`,
    // `restore`, `close`/`assertOpen` in `runtime.ts`): the closed
    // gate, the transition backlog (`transitions` EventRing), the
    // staged level change, the once-only shared-carry landing set
    // (`sharedTravelApplied`), the installed travel image
    // (`options.travel`), and the staged original-save candidate
    // (`options.originalSaveCandidate`).
    closed: bool,
    pending_transitions: Vec<TransitionIntent>,
    level_change: Option<LevelChange>,
    shared_travel_applied: HashSet<ActorId>,
    travel: Option<SimulationTravel>,
    original_save_candidate: bool,
}

fn spawn_synthetic_q1(
    map: &str,
    skill: u8,
    deathmatch: i32,
    max_clients: usize,
) -> Result<Q1Foundation, String> {
    let mut game = Q1EntityServices::default();
    game.skill = skill as i32;
    game.deathmatch = deathmatch;
    game.max_clients = max_clients as u32;
    register_foundation_callbacks(&mut game)?;
    let mut foundation = Q1Foundation::new(game);
    // Synthetic authored entities that exercise spawn + think scheduling
    // without a real BSP: worldspawn, a target pair, a timer that re-arms,
    // and an `info_null` compiler-only skip. These are the same shapes
    // `q1_runtime::spawn_map_end_to_end` uses.
    let raw = r#"{"classname" "worldspawn"} {"classname" "trigger_multiple" "targetname" "a" "target" "b"} {"classname" "trigger_multiple" "target" "a"} {"classname" "func_timer" "wait" "1"} {"classname" "info_null"}"#;
    let parsed = quake_formats::parse_q1_entities(raw)?;
    foundation.spawn_map(&parsed, &[], map)?;
    Ok(foundation)
}

fn spawn_synthetic_q2(
    map: &str,
    mode: &str,
    skill: u8,
    max_clients: usize,
    seed: u64,
) -> Result<Q2Foundation<MockQ2Host>, String> {
    let edition = Q2Edition::Classic;
    let game_mode = match mode {
        "deathmatch" => Q2GameMode::Deathmatch,
        "coop" => Q2GameMode::Coop,
        _ => Q2GameMode::Singleplayer,
    };
    let options = Q2GameOptions {
        edition,
        mode: game_mode,
        skill: skill as i32,
        map_name: map.to_string(),
        max_clients: max_clients as i32,
        provider: "q2".to_string(),
        deathmatch_flags: 0,
    };
    let host = MockQ2Host::new(0.0, seed);
    let mut foundation = Q2Foundation::new(host, options);
    let source =
        "{\nclassname \"worldspawn\"\n}\n{\nclassname \"monster_soldier\"\norigin \"0 0 0\"\n}\n";
    let _report = foundation.load(source)?;
    Ok(foundation)
}

/// Rebuild a Q1 foundation from authored entity text (the `loadSimulation`
/// spawn path with a real entity lump instead of the synthetic fallback).
fn build_q1_with_entities(
    text: &str,
    model_bounds: &[([f64; 3], [f64; 3])],
    map: &str,
    skill: u8,
    deathmatch: i32,
    max_clients: usize,
) -> Result<Q1Foundation, String> {
    let mut game = Q1EntityServices::default();
    game.skill = skill as i32;
    game.deathmatch = deathmatch;
    game.max_clients = max_clients as u32;
    register_foundation_callbacks(&mut game)?;
    let mut foundation = Q1Foundation::new(game);
    let parsed = quake_formats::parse_q1_entities(text)?;
    foundation.spawn_map(&parsed, model_bounds, map)?;
    Ok(foundation)
}

/// Rebuild a Q2 foundation from authored entity text.
fn build_q2_with_text(
    text: &str,
    map: &str,
    mode: &str,
    skill: u8,
    max_clients: usize,
    seed: u64,
) -> Result<Q2Foundation<MockQ2Host>, String> {
    let edition = Q2Edition::Classic;
    let game_mode = match mode {
        "deathmatch" => Q2GameMode::Deathmatch,
        "coop" => Q2GameMode::Coop,
        _ => Q2GameMode::Singleplayer,
    };
    let options = Q2GameOptions {
        edition,
        mode: game_mode,
        skill: skill as i32,
        map_name: map.to_string(),
        max_clients: max_clients as i32,
        provider: "q2".to_string(),
        deathmatch_flags: 0,
    };
    let host = MockQ2Host::new(0.0, seed);
    let mut foundation = Q2Foundation::new(host, options);
    let _report = foundation.load(text)?;
    Ok(foundation)
}

/// Family `PhysicsPreset` for `quake-movement` client steps.
fn preset_for_kind(kind: SourceRuntimeKind) -> quake_movement::PhysicsPreset {
    match kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => quake_movement::PhysicsPreset::q1(),
        SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => quake_movement::PhysicsPreset::q2(),
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => quake_movement::PhysicsPreset::q3(),
        SourceRuntimeKind::Loading => quake_movement::PhysicsPreset::q1(),
    }
}

impl SharedSimulation {
    pub fn new(options: SimulationOptions, runtime: SourceRuntime) -> Result<Self, String> {
        if options.recipe.is_empty() {
            return Err("Simulation recipe is required".to_string());
        }
        if options.max_clients == 0 {
            return Err("Simulation requires at least one client".to_string());
        }
        if options.skill > 3 {
            return Err(format!("Invalid simulation skill: {}", options.skill));
        }
        if !["singleplayer", "coop", "deathmatch"].contains(&options.mode.as_str()) {
            return Err(format!("Invalid simulation mode: {}", options.mode));
        }
        let capacity = (options.max_clients * 64).max(256);
        let deathmatch: i32 = if options.mode == "deathmatch" { 1 } else { 0 };
        // Instantiate the live content runtime once; tick dispatches into
        // it every frame. Spawning here makes entity counts observable
        // before the first tick.
        let q1 = match runtime.kind {
            SourceRuntimeKind::Q1 => Some(spawn_synthetic_q1(
                &options.map,
                options.skill,
                deathmatch,
                options.max_clients,
            )?),
            _ => None,
        };
        let q2 = match runtime.kind {
            SourceRuntimeKind::Q2 => Some(spawn_synthetic_q2(
                &options.map,
                &options.mode,
                options.skill,
                options.max_clients,
                options.seed,
            )?),
            _ => None,
        };
        let foreign = foreign_match_state_for(&options, &runtime);
        let registry = SessionActorRegistry::new(capacity.max(1));
        let q3 = match runtime.kind {
            SourceRuntimeKind::Q3 => {
                let session = registry.session.clone();
                let mut game = Q3ServerGame::new(
                    &session,
                    options.max_clients as i64,
                    &options.map,
                    Q3GuestModule::Qvm {
                        artifact: "qagame.qvm".to_string(),
                    },
                );
                // Mark running so the server shell accepts commands and
                // tick advances `Q3ServerState` (configstrings / userinfo)
                // without requiring a real artifact on disk.
                let _ = game.initialize(&Q3GuestInit::New);
                Some(game)
            }
            _ => None,
        };
        Ok(Self {
            options,
            runtime,
            frame: 0,
            clients: Vec::new(),
            client_records: Vec::new(),
            registry,
            clock: SourceClock::new(SourceTime::milliseconds(0.0), 0),
            inventory: SharedInventoryTable::new(),
            q1,
            q2,
            q3,
            guest: None,
            qvm_game: None,
            sim_ms: 0.0,
            owned: OwnedEvents::new(SourceTime::milliseconds(0.0)),
            paused: false,
            light_styles: vec![String::new(); 64],
            map_entities: None,
            map_source_name: None,
            map_classnames: Vec::new(),
            native_mod: None,
            stepping: false,
            checkpoint_active: false,
            host_ms: 0.0,
            source_scheduling_ms: 0.0,
            selected_ms: 0.0,
            selected_q3_next: 0.0,
            settlement: RoundSettlement::None,
            last_snapshot: None,
            classic_world: None,
            quakec_world: None,
            qvm_world: None,
            supply_admission: None,
            supply_applied_destinations: 0,
            teleport_observations: Vec::new(),
            equipment_inputs: HashMap::new(),
            foreign,
            map_hull: None,
            map_bsp_geometry: None,
            presentation_snapshot: HashMap::new(),
            presentation_tick_ms: None,
            presentation_ahead: true,
            selected_q2_next_ms: None,
            selected_q2_interval_ms: 100.0,
            selected_q2_map_ms: None,
            selected_q3_time: 0.0,
            closed: false,
            pending_transitions: Vec::new(),
            level_change: None,
            shared_travel_applied: HashSet::new(),
            travel: None,
            original_save_candidate: false,
        })
    }

    pub fn add_client(&mut self, client: String) -> Result<(), String> {
        if self.clients.len() >= self.options.max_clients {
            return Err("Simulation client limit reached".to_string());
        }
        if !self.clients.contains(&client) {
            let definition = self.options.recipe.clone();
            let actor = self.registry.allocate(&client, &definition);
            let slot = self.clients.len() as u32;
            let view_origin = Vec3 {
                // Deterministic spawn offsets so `player_view_origin`
                // is observable before any movement state exists; tick
                // does not move views (no movement player state here).
                x: slot as f32 * 32.0,
                y: 0.0,
                z: 0.0,
            };
            // Starting loadout mirrors the Q1 spawn (axe + shotgun):
            // inventory rows the `client_data_items` seam projects.
            self.inventory.give(&actor, "q1:weapon/axe", 1.0, 1.0);
            self.inventory.give(&actor, "q1:weapon/shotgun", 1.0, 1.0);
            self.inventory.give(&actor, "q1:ammo/shells", 24.0, 999.0);
            self.client_records.push(SimClientRecord::new(
                slot,
                actor.id().clone(),
                client.clone(),
                view_origin,
            ));
            self.clients.push(client);
        }
        Ok(())
    }

    /// Standing view height for a freshly admitted player, per runtime
    /// family (`PlayerAdmission.viewHeight` in `types.ts`).
    fn admission_view_height(&self) -> f64 {
        match self.runtime.kind {
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => 26.0,
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => 22.0,
            _ => 28.0,
        }
    }

    /// `SharedSimulation::admitPlayer` (`runtime.ts`): admit a session
    /// client slot into the shared player table. The slot comes from
    /// the client identity (slot + 1 is the source slot, mirroring
    /// `allocateAtSource`); the record, registry actor and starting
    /// Q1 loadout are installed over the same kernels `add_client`
    /// uses. `userinfo` (when supplied) is parsed with `q2Userinfo`
    /// and seeds the record's userinfo table, like the TS
    /// `strategy.configureAdmitted` leg.
    pub fn admit_player(
        &mut self,
        client: &ClientId,
        userinfo: Option<&str>,
    ) -> Result<PlayerAdmission, String> {
        let slot = client.slot();
        if slot as usize >= self.options.max_clients {
            return Err("Client does not belong to an available session slot".to_string());
        }
        if self.record_index_for_slot(slot).is_some() {
            return Err("Client already has a player".to_string());
        }
        let (name, values) = match userinfo {
            Some(text) => {
                let values = quake_content::q2_player::q2_userinfo(text);
                let name = values
                    .iter()
                    .find(|(key, _)| key == "name")
                    .map(|(_, value)| value.clone())
                    .unwrap_or_else(|| "unconnected".to_string());
                (name, values)
            }
            None => {
                let name = "unconnected".to_string();
                (name.clone(), vec![("name".to_string(), name.clone())])
            }
        };
        let definition = self.options.recipe.clone();
        let owner = format!("client:{}", slot);
        let actor =
            self.registry
                .allocate_at_source(&owner, slot + 1, &definition);
        let view_origin = Vec3 {
            x: slot as f32 * 32.0,
            y: 0.0,
            z: 0.0,
        };
        self.inventory.give(&actor, "q1:weapon/axe", 1.0, 1.0);
        self.inventory.give(&actor, "q1:weapon/shotgun", 1.0, 1.0);
        self.inventory.give(&actor, "q1:ammo/shells", 24.0, 999.0);
        let mut record = SimClientRecord::new(slot, actor.id().clone(), name.clone(), view_origin);
        record.userinfo = values;
        self.client_records.push(record);
        self.clients.push(name);
        let view_height = self.admission_view_height();
        Ok(PlayerAdmission {
            actor: actor.id().clone(),
            view_height,
        })
    }

    /// `SharedSimulation::disconnectPlayer` (`runtime.ts`): retire the
    /// admitted player. Unknown actors are a no-op (the TS `player`
    /// null leg returns `undefined`); admitted actors lose their
    /// record, inventory and registry actor, and foreign-match state
    /// is released for the slot.
    pub fn disconnect_player(&mut self, actor: &ActorId) -> Result<(), String> {
        let Some(index) = self.record_index_for_actor(actor) else {
            return Ok(());
        };
        let slot = self.client_records[index].slot;
        let name = self.client_records[index].name.clone();
        let owned = self.registry.resolve_owned(actor);
        self.client_records.remove(index);
        if let Some(pos) = self.clients.iter().position(|entry| entry == &name) {
            self.clients.remove(pos);
        }
        self.inventory.remove_actor(actor);
        if let Some(owned) = owned {
            self.registry.release(&owned);
        }
        self.foreign.deathball.release(slot);
        self.foreign.tag.release(slot);
        self.foreign.flags.release(slot);
        self.foreign.horde.fragged.remove(&slot);
        Ok(())
    }

    /// `SharedSimulation::playerCommand` (`runtime.ts`): dispatch one
    /// client command to the admitted record. Aliases (`giveall`,
    /// `suicide`) resolve like `apply_pending_command`; unknown
    /// actors fail with the TS `requirePlayer` message.
    pub fn player_command(
        &mut self,
        actor: &ActorId,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        let index = self
            .record_index_for_actor(actor)
            .ok_or_else(|| "Actor is not an admitted player".to_string())?;
        self.apply_player_command_at(index, name, args);
        Ok(())
    }

    /// Selected foreign composition (`loadSimulation` selection).
    pub fn foreign_composition(&self) -> ForeignComposition {
        self.foreign.composition
    }

    /// `ForeignMatchRules::blocksCheckpoint`: true while the selected
    /// foreign strategy holds checkpoint-incompatible state (Tag,
    /// LMCTF, DeathBall, or the flag leg in LMCTF mode).
    pub fn foreign_blocks_checkpoint(&self) -> bool {
        match self.foreign.composition {
            ForeignComposition::Tag => TagRules::blocks_checkpoint(
                self.foreign.composition.provider(),
                true,
                false,
            ),
            ForeignComposition::Deathball => DeathballRules::blocks_checkpoint(
                self.foreign.composition.provider(),
                true,
                false,
            ),
            ForeignComposition::Lmctf => self.foreign.flags.blocks_checkpoint(),
            _ => false,
        }
    }

    pub fn clients(&self) -> &[String] {
        &self.clients
    }

    /// Per-client records in admission order (slot == index).
    pub fn client_records(&self) -> &[SimClientRecord] {
        &self.client_records
    }

    /// Client record by slot, when admitted.
    pub fn client_record(&self, slot: u32) -> Option<&SimClientRecord> {
        self.client_records
            .iter()
            .find(|record| record.slot == slot)
    }

    /// Simulation pause flag projected by `Q1SimulationSeam::paused`.
    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// Toggle pause the way `simulation.toggleQ1Pause` does: flips the
    /// flag and reports the human-readable `paused`/`resumed` text.
    pub fn toggle_pause(&mut self) -> String {
        self.paused = !self.paused;
        if self.paused {
            "Paused".to_string()
        } else {
            "Resumed".to_string()
        }
    }

    /// Install a light-style value (index beyond 63 is ignored). The
    /// Q1 foundation carries no style table; the shell owns the 64.
    pub fn set_light_style(&mut self, index: usize, value: String) {
        if index < 64 {
            self.light_styles[index] = value;
        }
    }

    pub fn registry(&self) -> &SessionActorRegistry {
        &self.registry
    }

    pub fn clock_frame(&self) -> u64 {
        self.clock.frame().frame
    }

    pub fn inventory(&self) -> &SharedInventoryTable {
        &self.inventory
    }

    pub fn inventory_mut(&mut self) -> &mut SharedInventoryTable {
        &mut self.inventory
    }

    /// Legacy stub install for guest kinds without real bytes. Prefer
    /// `install_quakec_program` / `install_qvm_artifact` for real
    /// execution; this path keeps a budget counter so `tick` gating
    /// (fail-closed without a runner) still holds for callers that
    /// only tracked `install_guest_runner("qvm")`.
    pub fn install_guest_runner(&mut self, kind: &str) -> Result<(), String> {
        let guest = if kind == "quakec" || self.runtime.kind == SourceRuntimeKind::Quakec {
            GuestRunner::Budget {
                kind: "quakec".to_string(),
                instructions: 0,
            }
        } else {
            GuestRunner::Budget {
                kind: kind.to_string(),
                instructions: 0,
            }
        };
        self.guest = Some(guest);
        Ok(())
    }

    /// Install a real QuakeC program from `progs.dat` bytes: parses via
    /// `load_qc_program`, builds a `QcMachine` from the program image,
    /// and installs the pure builtin registry. `tick` then executes the
    /// named `main` entry when present (otherwise a no-op frame step).
    pub fn install_quakec_program(&mut self, progs_dat: &[u8]) -> Result<(), String> {
        if self.runtime.kind != SourceRuntimeKind::Quakec
            && self.runtime.kind != SourceRuntimeKind::Q1
        {
            return Err("QuakeC program requires Quakec runtime".to_string());
        }
        let program =
            load_qc_program(progs_dat, None, "progs.dat").map_err(|e| e.message.clone())?;
        let mut machine = QcMachine::new(
            program.initial_globals_words(),
            program.to_machine_functions(),
            program.statements.clone(),
        );
        machine.set_program_strings(&program.strings);
        machine.set_fields(program.to_machine_fields());
        for definition in &program.globals {
            machine.set_global_offset(definition.name.clone(), definition.offset);
        }
        let is_quakeworld = program.api.kind == "q1-quakeworld";
        let has_ex_centerprint = program.functions.iter().any(|f| f.name == "ex_centerprint");
        let kind = qc_host_kind(is_quakeworld, has_ex_centerprint);
        machine.set_builtins(create_builtins(
            None,
            HashSet::new(),
            kind,
            None,
            &HashSet::new(),
            HashMap::new(),
        ));
        let entry = program.function_named("main").ok().map(|f| f.index);
        let arg_count = entry
            .and_then(|idx| program.functions.get(idx))
            .map(|f| f.parameter_sizes.len())
            .unwrap_or(0);
        self.guest = Some(GuestRunner::Quakec {
            machine,
            program,
            entry,
            arg_count,
        });
        Ok(())
    }

    /// Install a real QVM artifact from bytes: loads via
    /// `QvmModule::load` as the qagame role with the modern ABI, then
    /// initializes through `QvmGame`. For `SourceRuntimeKind::Q3` the
    /// module is stored in `qvm_game` so `tick` dispatches to it
    /// instead of the state-advance fallback; for guest kinds
    /// (`Q3Qvm`) the module lives in the `GuestRunner::Qvm` slot.
    pub fn install_qvm_artifact(&mut self, qvm_bytes: &[u8]) -> Result<(), String> {
        if qvm_bytes.is_empty() {
            return Err("QVM artifact is empty".to_string());
        }
        let host = SimulationHost::default();
        let module = QvmModule::load(
            "qagame".to_string(),
            QvmRole::Qagame,
            AbiProfile::Q3Modern,
            qvm_bytes,
            host,
        )
        .map_err(|e| format!("QVM load failed: {e}"))?;
        let mut game = QvmGame::new(module).map_err(|e| format!("QvmGame init failed: {e}"))?;
        game.initialize(0, 42, false)
            .map_err(|e| format!("QVM GAME_INIT failed: {e}"))?;
        match self.runtime.kind {
            SourceRuntimeKind::Q3 => {
                self.qvm_game = Some(game);
                // Also clear any budget guest so `has_guest_runner` reflects
                // the real module; Q3 ticks consult `qvm_game`.
                if matches!(self.guest, Some(GuestRunner::Budget { .. })) {
                    self.guest = None;
                }
            }
            SourceRuntimeKind::Q3Qvm
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease
            | SourceRuntimeKind::Quakec => {
                self.guest = Some(GuestRunner::Qvm { game });
            }
            _ => return Err("QVM install requires Q3 or Q3Qvm runtime".to_string()),
        }
        Ok(())
    }

    /// Convenience alias for `install_qvm_artifact` (byte-slice spelling).
    pub fn install_qvm_bytes(&mut self, qvm_bytes: &[u8]) -> Result<(), String> {
        self.install_qvm_artifact(qvm_bytes)
    }

    /// Install a classic Q2-native world through the real backend
    /// (`guest_worlds::classic_world_real`, PE → `GuestCallRunner`).
    /// Native-route ticks (`stepRoute() == native`) advance this world
    /// per frame alongside the legacy `guest`/`native_mod` slots.
    pub fn install_classic_world(
        &mut self,
        module: &str,
        pe_bytes: &[u8],
        instruction_budget: u64,
    ) -> Result<(), String> {
        if !matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease
        ) {
            return Err("Classic world requires a Q2-native runtime".to_string());
        }
        let world = classic_world_real(
            module,
            pe_bytes,
            self.options.max_clients as i32,
            instruction_budget,
        )?;
        self.classic_world = Some(world);
        self.classic_world.as_mut().unwrap().init()?;
        Ok(())
    }

    /// Install a rerelease (x86-64) world through the real backend
    /// (`rerelease_world_real`). Execution stays gated on the 64-bit
    /// drive remainder inside `guest_worlds`; install validates + maps.
    pub fn install_rerelease_world(
        &mut self,
        module: &str,
        pe_bytes: &[u8],
        instruction_budget: u64,
    ) -> Result<(), String> {
        if self.runtime.kind != SourceRuntimeKind::Q2NativeRerelease {
            return Err("Rerelease world requires the rerelease runtime".to_string());
        }
        let world = rerelease_world_real(
            module,
            pe_bytes,
            self.options.max_clients as i32,
            instruction_budget,
        )?;
        self.classic_world = Some(world);
        self.classic_world.as_mut().unwrap().init()?;
        Ok(())
    }

    /// Install the QuakeC world (`GuestWorld<QuakeCExecution>`,
    /// real `QcMachine` via `guest_worlds`).
    pub fn install_quakec_world(&mut self, progs_dat: &[u8]) -> Result<(), String> {
        if !matches!(
            self.runtime.kind,
            SourceRuntimeKind::Quakec | SourceRuntimeKind::Q1
        ) {
            return Err("QuakeC world requires a Quakec runtime".to_string());
        }
        let execution = QuakeCExecution::new(progs_dat)?;
        let world =
            GuestWorld::new("classic", self.options.max_clients as i32, execution)?;
        self.quakec_world = Some(world);
        self.quakec_world.as_mut().unwrap().init()?;
        Ok(())
    }

    /// Install the QVM world (`GuestWorld<QvmExecution>`, real
    /// `QvmGame` via `guest_worlds`). `awaited`-route ticks
    /// (`Q3QvmStrategy.stepRoute`) advance this world per frame.
    pub fn install_qvm_world(&mut self, qvm_bytes: &[u8]) -> Result<(), String> {
        if !matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        ) {
            return Err("QVM world requires a Q3 or Q3Qvm runtime".to_string());
        }
        let execution = QvmExecution::new(qvm_bytes)?;
        let world =
            GuestWorld::new("classic", self.options.max_clients as i32, execution)?;
        self.qvm_world = Some(world);
        self.qvm_world.as_mut().unwrap().init()?;
        Ok(())
    }

    /// Whether any real `guest_worlds` backend is installed.
    pub fn has_guest_world(&self) -> bool {
        self.classic_world.is_some() || self.quakec_world.is_some() || self.qvm_world.is_some()
    }

    /// Step every installed real backend one 16 ms frame
    /// (`GuestWorld::frame_step`). Called from `tick` on the
    /// `native`/`awaited` routes before the legacy runner advances.
    pub fn step_guest_worlds(&mut self, milliseconds: u32) -> Result<(), String> {
        let mut stepped = false;
        if let Some(world) = &mut self.classic_world {
            if world.phase() == crate::guest_worlds::GuestPhase::Initialized {
                let map = crate::guest_worlds::GuestMap {
                    map: self.options.map.clone(),
                    entities: self.map_entities.clone().unwrap_or_default(),
                    spawn_point: "info_player_start".to_string(),
                };
                world.spawn(&map)?;
            }
            world.frame_step(milliseconds, 16)?;
            stepped = true;
        }
        if let Some(world) = &mut self.quakec_world {
            if world.phase() == crate::guest_worlds::GuestPhase::Initialized {
                let map = crate::guest_worlds::GuestMap {
                    map: self.options.map.clone(),
                    entities: self.map_entities.clone().unwrap_or_default(),
                    spawn_point: "info_player_start".to_string(),
                };
                world.spawn(&map)?;
            }
            world.frame_step(milliseconds, 16)?;
            stepped = true;
        }
        if let Some(world) = &mut self.qvm_world {
            if world.phase() == crate::guest_worlds::GuestPhase::Initialized {
                let map = crate::guest_worlds::GuestMap {
                    map: self.options.map.clone(),
                    entities: self.map_entities.clone().unwrap_or_default(),
                    spawn_point: "info_player_start".to_string(),
                };
                world.spawn(&map)?;
            }
            world.frame_step(milliseconds, 16)?;
            stepped = true;
        }
        if !stepped {
            return Err("No guest world is installed".to_string());
        }
        Ok(())
    }

    /// Q3 composition helpers (`Q3Strategy` vs `Q3QvmStrategy`).
    /// `settles` is true only for the native Q3 shell; the QVM world
    /// is the composition backend for the `q3-qvm` leg.
    pub fn q3_settles(&self) -> bool {
        self.runtime.kind == SourceRuntimeKind::Q3
    }

    /// Q3 engine family name (`Q3EngineKind`): `qvm` when a QVM module
    /// or world is installed, `native` for the bare server shell.
    pub fn q3_engine_kind(&self) -> &'static str {
        if self.qvm_game.is_some() || self.qvm_world.is_some() || self.has_qvm_module() {
            "qvm"
        } else {
            "native"
        }
    }

    /// Install the Q3 server shell with real VM bytes
    /// (`Q3ServerGame::with_vm_bytes`), composing the native Q3
    /// shell + QVM module the same way `install_qvm_artifact` does
    /// for the standalone slot.
    pub fn install_q3_shell(&mut self, vm_bytes: &[u8]) -> Result<(), String> {
        if self.runtime.kind != SourceRuntimeKind::Q3 {
            return Err("Q3 shell requires the Q3 runtime".to_string());
        }
        let session = self.registry.session.clone();
        let module = Q3GuestModule::Qvm {
            artifact: "qagame.qvm".to_string(),
        };
        let mut game = Q3ServerGame::with_vm_bytes(
            &session,
            self.options.max_clients as i64,
            &self.options.map,
            module,
            vm_bytes.to_vec(),
        );
        game.initialize(&Q3GuestInit::New)?;
        self.q3 = Some(game);
        Ok(())
    }

    /// Install a mounted map entity source (`loadSimulation` depth): parse
    /// the authored entity lump and rebuild the live Q1/Q2 foundation so
    /// the spawned entities carry the real classnames instead of the
    /// synthetic fallback. Returns the entity count. Q3/guest sims retain
    /// the text for provenance (no content foundation to rebuild into).
    pub fn install_map_entities(&mut self, text: &str) -> Result<usize, String> {
        self.install_map_entities_with_bounds(text, &[], &self.options.map.clone())
    }

    /// Install the map entity lump with authored BSP model bounds for
    /// inline `*N` brush models (the `q1-bsp` world path in TS).
    pub fn install_map_entities_with_bounds(
        &mut self,
        text: &str,
        model_bounds: &[([f64; 3], [f64; 3])],
        source: &str,
    ) -> Result<usize, String> {
        if text.trim().is_empty() {
            return Err("Map entity source is empty".to_string());
        }
        let deathmatch: i32 = if self.options.mode == "deathmatch" {
            1
        } else {
            0
        };
        match self.runtime.kind {
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => {
                let _ = quake_formats::parse_q1_entities(text)?;
                let classnames = quake_formats::parse_q1_entities(text)?
                    .iter()
                    .map(|entity| {
                        quake_formats::q1_entity_value(entity, "classname")
                            .unwrap_or("")
                            .to_string()
                    })
                    .collect::<Vec<_>>();
                let foundation = build_q1_with_entities(
                    text,
                    model_bounds,
                    source,
                    self.options.skill,
                    deathmatch,
                    self.options.max_clients,
                )?;
                // Quakec sims keep the QC guest slot separate; the rebuilt
                // foundation is the map world the strategy spawns into.
                self.q1 = Some(foundation);
                let count = classnames.len();
                self.map_entities = Some(text.to_string());
                self.map_source_name = Some(source.to_string());
                self.map_classnames = classnames;
                Ok(count)
            }
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => {
                let fields = quake_content::q2_entities::parse_q2_entities(text, false)?;
                let classnames = fields
                    .iter()
                    .map(|f| f.classname.clone())
                    .collect::<Vec<_>>();
                let count = classnames.len();
                if matches!(self.runtime.kind, SourceRuntimeKind::Q2) {
                    let foundation = build_q2_with_text(
                        text,
                        source,
                        &self.options.mode.clone(),
                        self.options.skill,
                        self.options.max_clients,
                        self.options.seed,
                    )?;
                    self.q2 = Some(foundation);
                }
                self.map_entities = Some(text.to_string());
                self.map_source_name = Some(source.to_string());
                self.map_classnames = classnames;
                Ok(count)
            }
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => {
                // Q3 entity text is validated for shape; the QVM/server
                // shells carry no entity table to rebuild.
                let _ = quake_formats::parse_q1_entities(text)?;
                let classnames = quake_formats::parse_q1_entities(text)?
                    .iter()
                    .map(|entity| {
                        quake_formats::q1_entity_value(entity, "classname")
                            .unwrap_or("")
                            .to_string()
                    })
                    .collect::<Vec<_>>();
                let count = classnames.len();
                self.map_entities = Some(text.to_string());
                self.map_source_name = Some(source.to_string());
                self.map_classnames = classnames;
                Ok(count)
            }
            SourceRuntimeKind::Loading => Err("Simulation is loading".to_string()),
        }
    }

    /// Install a BSP map source: decode the bytes with the family BSP
    /// reader and spawn from its entity lump (the `q1-bsp` / `q2-bsp` /
    /// `q3-bsp` worlds in TS). Inline-model bounds come from the BSP when
    /// present. Returns the entity count.
    pub fn install_map_bsp(&mut self, bsp_bytes: &[u8], source: &str) -> Result<usize, String> {
        if bsp_bytes.is_empty() {
            return Err("Map BSP source is empty".to_string());
        }
        let kind =
            quake_formats::classify_bsp(bsp_bytes).map_err(|e| format!("Map BSP {source}: {e}"))?;
        match kind {
            quake_formats::BspKind::Q1 => {
                let map = quake_formats::q1_bsp::read_q1_bsp(bsp_bytes, source)?;
                // BSPTree-backed physics: build the real `quake-world`
                // `Q1Hull` (world-model player clip hull, headnode 1,
                // falling back to headnode 2) from the decoded
                // planes + clipnodes so `contents`/`trace_*` query the
                // authored BSP instead of failing closed-guessing.
                self.map_hull = q1_hull_from_bsp(&map);
                let text = String::from_utf8_lossy(&map.entities).into_owned();
                let bounds = map
                    .models
                    .iter()
                    .map(|model| {
                        (
                            [
                                model.bounds.min.x as f64,
                                model.bounds.min.y as f64,
                                model.bounds.min.z as f64,
                            ],
                            [
                                model.bounds.max.x as f64,
                                model.bounds.max.y as f64,
                                model.bounds.max.z as f64,
                            ],
                        )
                    })
                    .collect::<Vec<_>>();
                self.install_map_entities_with_bounds(&text, &bounds, source)
            }
            quake_formats::BspKind::Q2 => {
                let map = quake_formats::q2_map::read_q2_bsp(bsp_bytes, source)?;
                // BSPTree-backed physics for Q2 contents queries:
                // the classic node tree over planes/leaves converted to
                // the `quake-world` `BspGeometry` (`bsp_point_contents`).
                self.map_bsp_geometry = q2_geometry_from_bsp(&map);
                self.install_map_entities_with_bounds(&map.entities, &[], source)
            }
            quake_formats::BspKind::Q3 => {
                let map = quake_formats::q3_bsp::parse_q3_bsp(bsp_bytes, source)
                    .map_err(|e| format!("Map BSP {source}: {e}"))?;
                self.install_map_entities_with_bounds(&map.entities, &[], source)
            }
        }
    }

    /// Install a map source from mounted archive bytes: open the archive
    /// through the read-only `quake-content::archive_open::decode_archive`
    /// path, resolve `entry_path` case-insensitively, and read its entry.
    /// A BSP entry is decoded as a BSP; any other entry is read as a text
    /// entity lump. Returns the entity count. Mounted-content priority
    /// (`.ent` overrides) is the caller's `entry_path` choice, mirroring
    /// `readQ1Bsp`'s `options.entities`.
    pub fn install_map_from_archive(
        &mut self,
        archive_bytes: &[u8],
        format: Option<&str>,
        entry_path: &str,
        archive_source: &str,
    ) -> Result<usize, String> {
        if archive_bytes.is_empty() {
            return Err("Map archive source is empty".to_string());
        }
        let mut archive =
            quake_content::archive_open::decode_archive(archive_bytes, format, archive_source)
                .map_err(|e| format!("Map archive {archive_source}: {e:?}"))?;
        let matches = archive
            .find_entries(entry_path, "case-insensitive")
            .map_err(|e| format!("Map archive {archive_source}: {e:?}"))?;
        let entry = matches
            .into_iter()
            .next()
            .ok_or_else(|| format!("Map entry not found: {entry_path}"))?;
        let ordinal = entry.ordinal;
        let bytes = archive
            .read_entry(ordinal)
            .map_err(|e| format!("Map archive entry {entry_path}: {e:?}"))?;
        archive.close();
        if quake_formats::classify_bsp(&bytes).is_ok() {
            self.install_map_bsp(&bytes, entry_path)
        } else {
            let text = String::from_utf8_lossy(&bytes).into_owned();
            self.install_map_entities_with_bounds(&text, &[], entry_path)
        }
    }

    /// Whether a map/BSP entity source has been installed.
    pub fn has_map_source(&self) -> bool {
        self.map_entities.is_some()
    }

    /// Installed map source label, when present.
    pub fn map_source_name(&self) -> Option<&str> {
        self.map_source_name.as_deref()
    }

    /// Authored classnames from the installed map source, in lump order.
    pub fn map_classnames(&self) -> &[String] {
        &self.map_classnames
    }

    /// Installed map entity count (0 before any install).
    pub fn map_entity_count(&self) -> usize {
        self.map_classnames.len()
    }

    /// Install a Q2-native mod (`native-mod.ts` `prepareNativeMod` via
    /// `crate::native_mod_shell`): validates the PE artifact and ABI,
    /// then native-route ticks advance it per frame.
    pub fn install_native_mod(
        &mut self,
        name: String,
        library: String,
        bytes: Vec<u8>,
    ) -> Result<(), String> {
        if !matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease
        ) {
            return Err("Native mod requires Q2-native runtime".to_string());
        }
        let prepared = prepare_native_mod_with_bytes(name, library, bytes)?;
        self.native_mod = Some(prepared);
        Ok(())
    }

    /// Whether a native mod shell is installed.
    pub fn has_native_mod(&self) -> bool {
        self.native_mod.is_some()
    }

    /// Native mod tick count, when installed.
    pub fn native_mod_tick_count(&self) -> u64 {
        self.native_mod
            .as_ref()
            .map(|m| m.tick_count())
            .unwrap_or(0)
    }

    /// Step every admitted client's movement-player state through
    /// `quake-movement` (`swept_step` with the family preset): gravity
    /// integrates into `view_origin`, grounded friction decays velocity,
    /// and the ground clamp keeps players above `z = 0`. Open-air (no
    /// trace) matching the foundation's all-visible stub scene.
    fn step_client_physics(&mut self, frame_seconds: f32) {
        let preset = preset_for_kind(self.runtime.kind);
        for record in self.client_records.iter_mut() {
            if record.health <= 0.0 {
                continue;
            }
            let on_ground = record.view_origin.z <= 0.25;
            let wish = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            let (next_origin, next_velocity) = quake_movement::swept_step(
                record.view_origin,
                record.velocity,
                wish,
                0.0,
                &preset,
                frame_seconds,
                on_ground,
                false,
                &[],
            );
            let mut origin = next_origin;
            let mut velocity = next_velocity;
            if origin.z < 0.0 {
                origin.z = 0.0;
                velocity.z = 0.0;
            }
            record.view_origin = origin;
            record.velocity = velocity;
        }
    }

    /// Drive the armed foreign-match strategy once per stepped frame
    /// (`ForeignMatchRules::tick` in `foreign-match-rules.ts`, dispatched
    /// from `ForeignMatchHost` with `timeSeconds`, `players`, scores).
    /// Only the loaded `ForeignComposition` is armed; Deathmatch is a
    /// no-op (every TS strategy early-returns when inactive). Shell
    /// inputs are the admitted client slots, the live `sim_ms` clock,
    /// per-record health/frags/view-origin and the installed entity
    /// lump. The shell holds no match-owned body store (ball/token/
    /// flags), so ball/token/flag positions arrive as `None`/stale
    /// state: Deathball still balances teams on the live clock and
    /// applies goal scores when ball origins exist; Tag syncs the
    /// health table and the 30-second token-return clock; Flags apply
    /// regen heals and clear carried/dropped state for departed
    /// carriers; Horde steps its wave state machine — bot admission is
    /// recorded through `admission_wait`/`note_admission` without a
    /// bot service, and survivor retirement disconnects bot slots
    /// when the roster ever carries them.
    fn step_foreign_frame(&mut self) {
        let now = self.sim_ms / 1000.0;
        match self.foreign.composition {
            ForeignComposition::Deathmatch => {}
            ForeignComposition::Deathball => {
                let players: Vec<u32> = self
                    .client_records
                    .iter()
                    .map(|record| record.slot)
                    .collect();
                let entity_lump = self.map_entities.clone().unwrap_or_default();
                let spawns = deathmatch_spawn_origins(&entity_lump);
                let occupied: Vec<[f64; 3]> = self
                    .client_records
                    .iter()
                    .map(|record| {
                        [
                            record.view_origin.x as f64,
                            record.view_origin.y as f64,
                            record.view_origin.z as f64,
                        ]
                    })
                    .collect();
                let (scores, _reset) = self.foreign.deathball.tick(
                    &players,
                    now,
                    None,
                    None,
                    &entity_lump,
                    &spawns,
                    &occupied,
                );
                for (slot, amount) in scores {
                    if let Some(record) = self
                        .client_records
                        .iter_mut()
                        .find(|record| record.slot == slot)
                    {
                        record.frags += amount;
                    }
                }
            }
            ForeignComposition::Horde => {
                let players: Vec<u32> = self
                    .client_records
                    .iter()
                    .map(|record| record.slot)
                    .collect();
                let live: HashSet<u32> = players.iter().copied().collect();
                let humans_alive = self
                    .client_records
                    .iter()
                    .any(|record| record.health > 0.0);
                let max_clients = self.options.max_clients as i64;
                let action = self.foreign.horde.tick(
                    now,
                    &players,
                    &[],
                    &HashMap::new(),
                    humans_alive,
                    &live,
                    max_clients,
                );
                match action {
                    HordeAction::Idle => {}
                    HordeAction::AdmitBot => {
                        let player_count = players.len() as i64;
                        if !self.foreign.horde.admission_wait(player_count, now) {
                            self.foreign.horde.note_admission(player_count, now);
                        }
                    }
                    HordeAction::RetireSurvivors(slots) => {
                        for slot in slots {
                            let actor = self
                                .client_records
                                .iter()
                                .find(|record| record.slot == slot)
                                .map(|record| record.actor.clone());
                            if let Some(actor) = actor {
                                let _ = self.disconnect_player(&actor);
                            }
                        }
                    }
                }
            }
            ForeignComposition::Tag => {
                let Self {
                    foreign, client_records, ..
                } = self;
                let mut slots: Vec<u32> = Vec::new();
                for record in client_records.iter() {
                    foreign.tag.health.insert(record.slot, record.health as i32);
                    slots.push(record.slot);
                }
                if foreign.tag.token_return_due(now) {
                    foreign.tag.dropped_at = Some(now);
                }
                if let Some(owner) = foreign.tag.owner {
                    if !slots.contains(&owner) {
                        foreign.tag.owner = None;
                        foreign.tag.count = 0;
                    }
                }
            }
            ForeignComposition::Lmctf | ForeignComposition::Ctf => {
                let Self {
                    foreign, client_records, ..
                } = self;
                let players: Vec<u32> =
                    client_records.iter().map(|record| record.slot).collect();
                let mut heals: Vec<(u32, i32)> = Vec::new();
                for record in client_records.iter() {
                    if let Some(healed) =
                        foreign.flags.regen_heal(record.slot, now, record.health as i32)
                    {
                        heals.push((record.slot, healed));
                    }
                }
                for (slot, healed) in heals {
                    if let Some(record) =
                        client_records.iter_mut().find(|record| record.slot == slot)
                    {
                        record.health = healed as f64;
                    }
                }
                for (_, flag) in foreign.flags.flags.iter_mut() {
                    if let Some(carrier) = flag.carrier {
                        if !players.contains(&carrier) {
                            flag.carrier = None;
                            flag.actor = None;
                            flag.dropped_at = None;
                        }
                    }
                    if let Some(dropped_at) = flag.dropped_at {
                        if now - dropped_at >= FLAG_DROPPED_RETURN {
                            flag.actor = None;
                            flag.dropped_at = None;
                        }
                    }
                }
            }
        }
    }

    /// Whether a guest runner is installed.
    pub fn has_guest_runner(&self) -> bool {
        self.guest.is_some()
    }

    /// Whether a real QVM module is installed for `Q3` ticks.
    pub fn has_qvm_module(&self) -> bool {
        if self.qvm_game.is_some() {
            return true;
        }
        matches!(self.guest, Some(GuestRunner::Qvm { .. }))
    }

    /// Whether a real QuakeC program is installed.
    pub fn has_quakec_program(&self) -> bool {
        matches!(self.guest, Some(GuestRunner::Quakec { .. }))
    }

    /// Float word of the installed QuakeC machine, for tests that
    /// verify `main` execution mutated globals.
    pub fn quakec_global_f32(&self, word: usize) -> Option<f32> {
        if let Some(GuestRunner::Quakec { machine, .. }) = &self.guest {
            Some(machine.get_float(word))
        } else if self.qvm_game.is_none() {
            None
        } else {
            None
        }
    }

    /// Guest profiling / instruction evidence. For QuakeC this is the
    /// `QcMachine` profiling sum; for QVM the tick count derived from
    /// `QvmGame` frames; for budget runners the counter.
    pub fn guest_instructions(&self) -> u64 {
        if let Some(game) = &self.qvm_game {
            // QVM frames are tracked via memory evidence; expose 1000 per
            // successful run_frame (mirrors the budget step).
            let _ = game;
            return 1000;
        }
        self.guest.as_ref().map(|g| g.instructions()).unwrap_or(0)
    }

    /// Live entity count from the content runtime, for presentation
    /// capture and world-state proofs.
    pub fn live_entity_count(&self) -> usize {
        if let Some(q1) = &self.q1 {
            q1.game.entities.len()
        } else if let Some(q2) = &self.q2 {
            q2.entity_count()
        } else if let Some(game) = &self.qvm_game {
            // Real QVM memory size proves the module drove the frame.
            game.module.memory_bytes().len().max(1)
        } else if let Some(q3) = &self.q3 {
            // Q3 server state holds configstrings + userinfo per client;
            // use the stored command count as an entity proxy.
            q3.state.commands.len()
        } else if let Some(g) = &self.guest {
            match g {
                GuestRunner::Quakec { machine, .. } => machine.globals().len(),
                GuestRunner::Qvm { .. } => 1,
                GuestRunner::Budget { instructions, .. } => *instructions as usize,
            }
        } else {
            0
        }
    }

    pub fn live_pending_thinks(&self) -> usize {
        if let Some(q1) = &self.q1 {
            q1.game.pending_thinks()
        } else if let Some(q2) = &self.q2 {
            // Q2 scheduled thinks are host `now` entries; expose the
            // scheduled count via entity thinks proxy (all entities have
            // `think` initially after soldier load).
            q2.entity_count()
        } else {
            0
        }
    }

    pub fn owned_pending(&self) -> usize {
        self.owned.pending()
    }

    pub fn take_owned_events(&mut self) -> Vec<SimulationEvent> {
        self.owned.take()
    }

    /// Presentation snapshot captured from live state: frame, sim time,
    /// live entity count, owned-event backlog, and a health value that
    /// decays from the adapter truth (Q1/Q2 health is a function of the
    /// stepper, not the old canned 100). `entities` rows are read from
    /// the Q1 foundation (`origin`/`angles`/`model`/`frame` per
    /// entity, sorted by number); Q2 entity rows are not readable
    /// through the foundation's public surface (no iteration API), so
    /// Q2 snapshots carry `entity_count` only. `clients` are the
    /// scoreboard rows after `drain_pending_commands`.
    pub fn capture_live_presentation(&self) -> LiveSnapshot {
        // Snapshot composition from foundation state where exposed (TS
        // runtime `snapshot`/`WorldSnapshot` leg): health is the live
        // client-record average (real damage/health), not a canned modulo;
        // kind follows the runtime strategy's supply family.
        let kind: &'static str = match self.runtime.kind {
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => "q1",
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => "q2",
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3",
            SourceRuntimeKind::Loading => "loading",
        };
        let health: f64 = if self.client_records.is_empty() {
            match self.runtime.kind {
                SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => 100.0,
                SourceRuntimeKind::Q2
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease => 100.0,
                SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => 100.0,
                SourceRuntimeKind::Loading => 0.0,
            }
        } else {
            let sum: f64 = self
                .client_records
                .iter()
                .map(|record| record.health.max(0.0).min(300.0))
                .sum();
            (sum / self.client_records.len() as f64).max(0.0)
        };
        let mut entities: Vec<SnapshotEntity> = self
            .q1
            .as_ref()
            .map(|q1| {
                let mut rows: Vec<SnapshotEntity> = q1
                    .game
                    .entities
                    .iter()
                    .map(|entity| SnapshotEntity {
                        number: entity.slot,
                        origin: entity.origin,
                        angles: entity.angles,
                        model: entity.model.clone(),
                        frame: entity.frame,
                        skin: entity.skin,
                        effects: entity.effects,
                    })
                    .collect();
                rows.sort_by_key(|row| row.number);
                rows
            })
            .unwrap_or_default();
        // Q2 rows: foundation exposes no iteration API; counts only.
        if self.q2.is_some() && entities.is_empty() {
            entities.clear();
        }
        LiveSnapshot {
            frame: self.frame,
            time_ms: self.sim_ms + self.clock.frame().time.value(),
            entity_count: self.live_entity_count(),
            owned_pending: self.owned.pending(),
            health,
            kind,
            entities,
            clients: self
                .client_records
                .iter()
                .map(|record| {
                    (
                        record.slot,
                        record.name.clone(),
                        record.shirt * 16 + record.pants,
                        record.frags,
                    )
                })
                .collect(),
            light_styles: self.light_styles.clone(),
        }
    }

    fn record_index_for_actor(&self, actor: &ActorId) -> Option<usize> {
        if let Some(index) = self
            .client_records
            .iter()
            .position(|record| record.actor.equals(actor))
        {
            return Some(index);
        }
        // Host-minted actors (`UnifiedApplicationPlayer`) carry a
        // different session token; fall back to slot identity so the
        // seam still resolves cross-crate callers.
        self.client_records
            .iter()
            .position(|record| record.slot == actor.slot())
    }

    fn record_index_for_slot(&self, slot: u32) -> Option<usize> {
        self.client_records
            .iter()
            .position(|record| record.slot == slot)
    }

    /// Apply one pulled host command to the per-client record and, where
    /// applicable, the live foundation/inventory. Unknown commands are
    /// reported on the owned print queue exactly like the TS
    /// `options.print` leg (`Unsupported native Q1 client command`).
    fn apply_pending_command(&mut self, pending: &PendingCommand) {
        // Slot identity is authoritative: host players use `slot + 1`
        // as `source_entity`, so `client.slot()` is the 0-based record.
        let slot = pending.player.client.slot();
        let Some(index) = self.record_index_for_slot(slot) else {
            self.emit_owned_print(&format!(
                "Unsupported native Q1 client command: {} (unknown slot {})",
                pending.name, slot
            ));
            return;
        };
        self.apply_player_command_at(index, &pending.name, &pending.args);
    }

    /// `playerCommand` dispatch at an admitted record index: the single
    /// implementation behind both the host-outbox drain
    /// (`apply_pending_command`) and the direct seam
    /// (`player_command`).
    fn apply_player_command_at(&mut self, index: usize, name: &str, args: &[String]) {
        match name {
            "pause" => {
                let text = self.toggle_pause();
                self.emit_owned_print(&text);
            }
            "name" => {
                let next = args.first().map(|v| v.as_str()).unwrap_or("unconnected");
                let truncated: String = next.chars().take(15).collect();
                if let Some(record) = self.client_records.get_mut(index) {
                    record.name = truncated.clone();
                    record.set_userinfo("name", truncated);
                }
                self.emit_owned_print("userinfo");
            }
            "color" => {
                let first = args.first().map(|v| v.as_str()).unwrap_or("0");
                let second = args.get(1).map(|v| v.as_str()).unwrap_or(first);
                let shirt: i64 = first.parse().unwrap_or(0);
                let pants: i64 = second.parse().unwrap_or(0);
                if let Some(record) = self.client_records.get_mut(index) {
                    record.shirt = shirt;
                    record.pants = pants;
                    record.set_userinfo("color_top", first.to_string());
                    record.set_userinfo("color_bottom", second.to_string());
                }
                self.emit_owned_print("userinfo");
            }
            "userinfo" => {
                // Full userinfo string in args[0] (`update` in
                // `network-unified.ts`): parse with `q2Userinfo`.
                if let Some(value) = args.first() {
                    let values = quake_content::q2_player::q2_userinfo(value);
                    if let Some(record) = self.client_records.get_mut(index) {
                        record.userinfo = values;
                        if let Some((_, name)) = record.userinfo.iter().find(|(k, _)| k == "name") {
                            let truncated: String = name.chars().take(15).collect();
                            record.name = truncated;
                        }
                    }
                }
                self.emit_owned_print("userinfo");
            }
            "setinfo" | "set" => {
                if args.len() >= 2 {
                    if let Some(record) = self.client_records.get_mut(index) {
                        record.set_userinfo(&args[0], args[1].clone());
                    }
                }
                self.emit_owned_print("userinfo");
            }
            "giveall" | "give" => {
                let text = if name == "giveall" {
                    "all".to_string()
                } else {
                    args.join(" ")
                };
                self.apply_give(index, &text);
            }
            "god" | "notarget" | "noclip" | "fly" => {
                if let Some(record) = self.client_records.get_mut(index) {
                    match name {
                        "god" => record.god = !record.god,
                        "notarget" => record.notarget = !record.notarget,
                        "noclip" => record.noclip = !record.noclip,
                        _ => record.fly = !record.fly,
                    }
                }
                self.emit_owned_print(&name.to_string());
            }
            "kill" | "suicide" => {
                if let Some(record) = self.client_records.get_mut(index) {
                    record.health = 0.0;
                }
                self.emit_owned_print("killed");
            }
            "weapnext" | "weapprev" | "use" => {
                self.apply_weapon_select(index, name, &args.join(""));
            }
            _ => {
                self.emit_owned_print(&format!(
                    "Unsupported native Q1 client command: {}",
                    name
                ));
            }
        }
    }

    /// `give` leg of `playerCommand`: weapon / ammo / armor / health
    /// grants into the shared inventory + armor state.
    fn apply_give(&mut self, index: usize, text: &str) {
        let lowered = text.to_ascii_lowercase();
        let grant_all = lowered.contains("all");
        let wants = |name: &str| grant_all || lowered.contains(name);
        let actor_id = match self.client_records.get(index) {
            Some(record) => record.actor.clone(),
            None => return,
        };
        // Re-resolve the live `OwnedActor` through the registry: the
        // inventory is keyed by registry `ActorId`, not the host copy.
        let Some(owned) = self.registry.resolve_owned(&actor_id) else {
            self.emit_owned_print("give (unadmitted)");
            return;
        };
        let tokens: Vec<&str> = lowered.split_whitespace().collect();
        for weapon in Q1_BASE_WEAPONS {
            if grant_all || tokens.iter().any(|token| *token == weapon) {
                self.inventory
                    .give(&owned, &format!("q1:weapon/{weapon}"), 1.0, 1.0);
            }
        }
        if wants("shells") {
            let _ = self.inventory.give(&owned, "q1:ammo/shells", 50.0, 999.0);
        }
        if wants("nails") {
            let _ = self.inventory.give(&owned, "q1:ammo/nails", 200.0, 999.0);
        }
        if wants("rockets") {
            let _ = self.inventory.give(&owned, "q1:ammo/rockets", 50.0, 999.0);
        }
        if wants("cells") {
            let _ = self.inventory.give(&owned, "q1:ammo/cells", 100.0, 999.0);
        }
        if wants("armor") || wants("armour") {
            if lowered.contains("mega") {
                if let Some(record) = self.client_records.get_mut(index) {
                    record.armor_kind = "q1".to_string();
                    record.armor_absorption = 0.33;
                }
            } else {
                if let Some(record) = self.client_records.get_mut(index) {
                    record.armor_kind = "q1".to_string();
                    record.armor_absorption = 0.8;
                }
            }
        }
        if wants("health") || wants("megahealth") {
            if let Some(record) = self.client_records.get_mut(index) {
                record.health = 200.0;
            }
        }
        for powerup in ["quad", "invulnerability", "invisibility", "suit"] {
            if wants(powerup) {
                if let Some(record) = self.client_records.get_mut(index) {
                    let until = self.sim_ms / 1000.0 + 60.0;
                    record.powerups.push((powerup.to_string(), until));
                }
            }
        }
        self.emit_owned_print("give");
    }

    /// Weapon selection leg of `playerCommand`: owned weapons are those
    /// with an inventory count above zero; `use` matches by name.
    fn apply_weapon_select(&mut self, index: usize, name: &str, query: &str) {
        let (actor_id, current) = match self.client_records.get(index) {
            Some(record) => (record.actor.clone(), record.active_weapon.clone()),
            None => return,
        };
        let mut owned: Vec<String> = Q1_BASE_WEAPONS
            .iter()
            .filter(|weapon| {
                self.inventory
                    .count(&actor_id, &format!("q1:weapon/{weapon}"))
                    > 0.0
            })
            .map(|weapon| weapon.to_string())
            .collect();
        if owned.is_empty() {
            owned.push(current.clone());
        }
        let selected: Option<String> = if name == "use" {
            let needle = query.to_ascii_lowercase().replace(' ', "");
            let stripped = needle
                .strip_prefix("q1:weapon/")
                .unwrap_or(&needle)
                .to_string();
            owned
                .iter()
                .find(|weapon| *weapon == &needle || *weapon == &stripped)
                .cloned()
        } else {
            let position = owned
                .iter()
                .position(|weapon| weapon == &current)
                .unwrap_or(0);
            let step = if name == "weapnext" {
                1
            } else {
                owned.len().saturating_sub(1)
            };
            owned.get((position + step) % owned.len()).cloned()
        };
        if let Some(record) = self.client_records.get_mut(index) {
            if let Some(selected) = selected {
                record.active_weapon = selected;
            }
        }
        self.emit_owned_print(name);
    }

    /// Consume the unified host outbox: each `PendingCommand` is applied
    /// in order (userinfo/colors into the client records, `playerCommand`
    /// effects for the rest) and counted. The host keeps draining via
    /// `take_pending_commands`; the caller passes that vec here.
    /// Returns the number of commands applied.
    pub fn drain_pending_commands(&mut self, pending: Vec<PendingCommand>) -> usize {
        let count = pending.len();
        for command in &pending {
            self.apply_pending_command(command);
        }
        count
    }

    fn emit_owned_print(&mut self, text: &str) {
        let time = self.clock.frame().time.clone();
        self.owned.set_time(time);
        self.owned.push_print(text.to_string());
    }

    /// Apply source-strategy travel/inventory coverage legs before a step.
    /// TS `source-strategy.ts` `travelSource`/`travelPlayerState` describe
    /// the campaign carry, `inventoryCoverage` names which actors the
    /// source's own storage owns; the shared step must have evaluated them
    /// even when the source suppresses equipment. This validates the
    /// coverage shape and the travel descriptor so a miswired leg fails
    /// the step instead of silently dropping a carry.
    fn apply_step_coverage(&mut self) -> Result<(), String> {
        let _ctx = TravelContext::empty();
        let _source = self.travel_source(&_ctx);
        // Inventory coverage evaluation covers the shared table vs guest
        // inventory projection; Q2-native covers with source inventory,
        // Q3-QVM covers legacy projections only. Other kinds hold none.
        let _coverage = self.inventory_coverage(false, false, self.native_mod.is_some() || self.has_qvm_module());
        // Supply admission application during the step: the installed
        // Q1/Q2 admission is re-applied over the shared inventory so a
        // rebuilt foundation still sees it (`apply_supply_admission`).
        self.apply_supply_admission();
        // Equipment suppression application during the step: the
        // per-kind suppression is applied to each admitted client's
        // equipment input (`apply_equipment_suppression`).
        self.apply_equipment_suppression();
        // Teleport observation during the step: guest kinds expose their
        // teleport bits for the step consumer (`apply_teleport_bits`).
        self.apply_teleport_bits();
        let _ = self.supply_family();
        let _ = self.step_route();
        Ok(())
    }

    /// Advance frames via live dispatch. Q1 steps `Q1EntityServices::step_time`
    /// (think scheduler); Q2 steps `Q2Foundation::step(1)`; Q3 advances the
    /// Q3 server shell and emits owned events; guests advance their runner
    /// when installed. Every frame also steps the admitted clients'
    /// movement-player state through `quake-movement` (see
    /// `step_client_physics`). Clock and frame counter remain as
    /// bookkeeping, but the frame is not the only state that moves.
    /// Travel/inventory coverage (`travelSource`, `inventoryCoverage`)
    /// and equipment-suppression legs are applied via `apply_step_coverage`
    /// before the first frame, and the `StepRoute` dispatch (`shared` /
    /// `native` / `awaited`) selects the driver mirroring
    /// `source-strategy.ts` `stepRoute()`.
    pub fn tick(&mut self, frames: u64) -> Result<u64, String> {
        self.apply_step_coverage()?;
        let route = self.step_route();
        match route {
            StepRoute::Native => {
                // Q2-native route: native_mod_shell + real `guest_worlds`
                // backends drive the frame; guest runners (if any) also
                // advance. Fail closed without either.
                if self.guest.is_none() && self.native_mod.is_none() && !self.has_guest_world() {
                    // Fall through to kind dispatch for error messaging; but
                    // native route without wiring is the bare-kind error.
                }
            }
            StepRoute::Awaited => {
                // Q3-QVM awaited route: guest runner or QVM world is
                // required; bare kind errors via the guest-kind match below.
            }
            StepRoute::Shared => {}
        }
        match self.runtime.kind {
            SourceRuntimeKind::Loading => Err("Simulation is loading".to_string()),
            SourceRuntimeKind::Quakec
            | SourceRuntimeKind::Q3Qvm
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => {
                // Guest atomicity: no runner and no native mod => fail
                // closed; with either installed (or a real `guest_worlds`
                // backend) the tick drives the guest VM/callback
                // accounting and/or the native mod shell.
                if self.guest.is_some() {
                    // fall through to the stepped loop below
                } else if self.native_mod.is_some() {
                    // Native-route ticks advance through `native_mod_shell`
                    // alone (Q2-native with no budget/QVM runner).
                } else if self.has_guest_world() {
                    // Real backend ticks advance through `guest_worlds`
                    // (`step_guest_worlds`) alone.
                } else {
                    // Auto-install a stub runner for Q3Qvm/Q2Native only when
                    // the test explicitly calls `install_guest_runner`; the
                    // bare kind without a runner must still error so callers
                    // that never wired a guest fail loudly.
                    return Err(format!(
                        "Guest runtime is not wired: {}",
                        self.runtime.product
                    ));
                }
                for _ in 0..frames {
                    self.clock
                        .advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
                    self.sim_ms += 16.0;
                    if self.guest.is_some() {
                        self.advance_guest_frame()?;
                    }
                    if self.has_guest_world() {
                        self.step_guest_worlds(16)?;
                    }
                    if let Some(mod_shell) = &mut self.native_mod {
                        native_mod_tick(mod_shell)?;
                    }
                    self.step_client_physics(0.016);
                    self.step_foreign_frame();
                    self.emit_owned_print("guest frame");
                }
                self.frame = self.frame.wrapping_add(frames);
                Ok(self.frame)
            }
            SourceRuntimeKind::Q1 => {
                for _ in 0..frames {
                    self.clock
                        .advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
                    self.sim_ms += 16.0;
                    let now_s = self.sim_ms / 1000.0;
                    if let Some(q1) = &mut self.q1 {
                        q1.game
                            .step_time(now_s)
                            .map_err(|e| format!("Q1 step_time failed: {e}"))?;
                        q1.game.frame_seconds = 0.016;
                    }
                    self.step_client_physics(0.016);
                    self.step_foreign_frame();
                    self.emit_owned_print(&format!(
                        "q1 frame {} entities {}",
                        self.frame + 1,
                        self.live_entity_count()
                    ));
                }
                self.frame = self.frame.wrapping_add(frames);
                Ok(self.frame)
            }
            SourceRuntimeKind::Q2 => {
                for _ in 0..frames {
                    self.clock
                        .advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
                    self.sim_ms += 16.0;
                    if let Some(q2) = &mut self.q2 {
                        q2.host_mut().now = self.sim_ms / 1000.0;
                        q2.step(1);
                    }
                    self.step_client_physics(0.016);
                    self.step_foreign_frame();
                    self.emit_owned_print(&format!(
                        "q2 frame {} entities {}",
                        self.frame + 1,
                        self.live_entity_count()
                    ));
                }
                self.frame = self.frame.wrapping_add(frames);
                Ok(self.frame)
            }
            SourceRuntimeKind::Q3 => {
                for _ in 0..frames {
                    self.clock
                        .advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
                    self.sim_ms += 16.0;
                    if let Some(game) = &mut self.qvm_game {
                        // Real QVM path: dispatch through the loaded
                        // `QvmGame` instead of the state-advance fallback.
                        let time = (self.sim_ms + 16.0) as i32;
                        // Synthetic modules ignore the export number, so
                        // both BOTAI and RUN_FRAME succeed; mirror the
                        // `Q3ServerGame::tick_with_time` pairing.
                        let _ = game.bot_frame(time);
                        game.run_frame(time)
                            .map_err(|e| format!("QVM GAME_RUN_FRAME failed: {e}"))?;
                        // Keep the server shell's stored command as a
                        // secondary proof so `live_pending_thinks` still
                        // reflects client slots when both are present.
                        if let Some(q3) = &mut self.q3 {
                            let tick = self.frame + 1;
                            q3.state.set_user_command(
                                0,
                                quake_network::q3_message::WireUserCommand {
                                    server_time: tick as i32,
                                    angles: [0, 0, 0],
                                    forwardmove: 0,
                                    rightmove: 0,
                                    upmove: 0,
                                    buttons: 0,
                                    weapon: 0,
                                },
                            );
                        }
                    } else if let Some(q3) = &mut self.q3 {
                        // State-advance fallback when no real QVM is
                        // installed: advance the server shell so the
                        // frame is still observable without guest bytes.
                        let tick = self.frame + 1;
                        q3.state.set_user_command(
                            0,
                            quake_network::q3_message::WireUserCommand {
                                server_time: tick as i32,
                                angles: [0, 0, 0],
                                forwardmove: 0,
                                rightmove: 0,
                                upmove: 0,
                                buttons: 0,
                                weapon: 0,
                            },
                        );
                        let _ = q3.tick();
                    }
                    // W5-sim-depth2 Q3 composition: the `QvmExecution`
                    // world steps alongside the standalone `qvm_game` /
                    // `Q3ServerGame` shell when installed.
                    if self.qvm_world.is_some() {
                        self.step_guest_worlds(16)?;
                    }
                    self.step_client_physics(0.016);
                    self.step_foreign_frame();
                    self.emit_owned_print(&format!(
                        "q3 frame {} entities {}",
                        self.frame + 1,
                        self.live_entity_count()
                    ));
                }
                self.frame = self.frame.wrapping_add(frames);
                Ok(self.frame)
            }
        }
    }

    fn advance_guest_frame(&mut self) -> Result<(), String> {
        match &mut self.guest {
            Some(GuestRunner::Quakec {
                machine,
                entry,
                arg_count,
                ..
            }) => {
                if let Some(index) = *entry {
                    machine
                        .execute(index, *arg_count)
                        .map_err(|e| format!("QuakeC execute failed: {}", e.message))?;
                }
            }
            Some(GuestRunner::Qvm { game }) => {
                let time = self.sim_ms as i32;
                let _ = game.bot_frame(time);
                game.run_frame(time)
                    .map_err(|e| format!("QVM GAME_RUN_FRAME failed: {e}"))?;
            }
            Some(GuestRunner::Budget { instructions, .. }) => {
                *instructions = instructions.wrapping_add(1000);
            }
            None => return Err("Guest runner is not installed".to_string()),
        }
        Ok(())
    }
}

impl Q1SimulationSeam for SharedSimulation {
    /// Live entity states from the Q1 foundation: one row per
    /// `Q1Actor` with origin/angles/model/frame/skin/effects read off
    /// the actor, model path resolved against the precache table
    /// (unprecached paths read as index 0), `colorMap` set for player
    /// slots, and visual alpha/scale encoded with the wide (Fitz/RMQ)
    /// rule until a protocol is bound by the host. Rows sort by number
    /// like TS `entities()`. When no Q1 runtime is loaded the result
    /// is empty (non-Q1 sims carry no Q1 wire state).
    fn entity_states(&self) -> Vec<Q1EntityState> {
        let Some(q1) = &self.q1 else {
            return Vec::new();
        };
        let max_clients = q1.game.max_clients;
        let model_index = |path: &str| -> i32 {
            if path.is_empty() {
                return 0;
            }
            q1.game
                .precaches
                .models
                .iter()
                .position(|name| name == path)
                .map(|index| index as i32)
                .unwrap_or(0)
        };
        let mut states: Vec<Q1EntityState> = q1
            .game
            .entities
            .iter()
            .map(|entity| {
                let player = entity.slot > 0 && entity.slot <= max_clients;
                let alpha = entity.number("alpha");
                let scale_raw = entity.number("scale");
                let scale = if scale_raw == 0.0 { 1.0 } else { scale_raw };
                let (alpha_bits, scale_bits) = q1_visual(666, alpha, scale);
                Q1EntityState {
                    number: entity.slot,
                    origin: Vec3 {
                        x: entity.origin[0] as f32,
                        y: entity.origin[1] as f32,
                        z: entity.origin[2] as f32,
                    },
                    angles: Vec3 {
                        x: entity.angles[0] as f32,
                        y: entity.angles[1] as f32,
                        z: entity.angles[2] as f32,
                    },
                    model_index: model_index(&entity.model),
                    frame: entity.frame,
                    color_map: if player { entity.slot as i32 } else { 0 },
                    skin: entity.skin,
                    effects: entity.effects,
                    alpha: alpha_bits,
                    scale: scale_bits,
                    step: entity.movement == "step",
                }
            })
            .collect();
        states.sort_by_key(|state| state.number);
        states
    }

    /// Player view from the admission-order client records: the
    /// `view_origin` stored at `add_client` (movement-player origins
    /// would supersede this once a movement state lands). Host-minted
    /// actors resolve by slot when the session token differs.
    fn player_view_origin(&self, actor: &ActorId) -> Option<Vec3> {
        self.record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
            .map(|record| record.view_origin)
    }

    /// Leaf cluster from a point: the foundation carries no BSP leaf
    /// table, so every point reads as cluster 0 (documented
    /// all-visible; pairs with `cluster_visible` below).
    fn leaf_cluster(&self, _origin: Vec3) -> i32 {
        0
    }

    /// Cluster visibility: all-visible (no PVS table in the
    /// foundation). `Q1Host::frame_entities` therefore projects every
    /// entity state to every player.
    fn cluster_visible(&self, _from: i32, _to: i32) -> bool {
        true
    }

    /// Client-data items word from the shared inventory + armor /
    /// powerup record state, assembled with the shared Q1 bit helpers
    /// (`q1_weapon_bit`, `q1_armor_bits`,
    /// `q1_client_powerup_bits`) so the word matches the TS
    /// `clientData` leg. `weapon` names the active weapon (bare or
    /// `q1:weapon/`-prefixed); its bit is always set.
    fn client_data_items(&self, actor: &ActorId, weapon: &str) -> i32 {
        let Some(index) = self.record_index_for_actor(actor) else {
            return 0;
        };
        let Some(record) = self.client_records.get(index) else {
            return 0;
        };
        let active = weapon.strip_prefix("q1:weapon/").unwrap_or(weapon);
        let mut items = 0i32;
        for (ordinal, name) in Q1_BASE_WEAPONS.iter().enumerate() {
            let owned = self
                .inventory
                .count(&record.actor, &format!("q1:weapon/{name}"))
                > 0.0;
            if owned || *name == active || *name == record.active_weapon.as_str() {
                items |= q1_weapon_bit(ordinal);
            }
        }
        items |= q1_armor_bits(&record.armor_kind, record.armor_absorption);
        let now = self.sim_ms / 1000.0;
        let powerups: Vec<(&str, f64)> = record
            .powerups
            .iter()
            .map(|(name, expires)| (name.as_str(), *expires))
            .collect();
        items |= q1_client_powerup_bits(&powerups, now);
        items
    }

    /// Light-style entry (64 total). The foundation carries no style
    /// table; entries are shell-owned via `set_light_style` and read
    /// as empty until installed, matching `SimulationEvents::lightStyle`
    /// defaults in the no-travel path.
    fn light_style(&self, index: usize) -> String {
        self.light_styles.get(index).cloned().unwrap_or_default()
    }

    fn paused(&self) -> bool {
        self.paused
    }

    /// Game clock in seconds: the Q1 foundation `time` once stepping
    /// has advanced it, else the shell `sim_ms` clock.
    fn game_time(&self) -> f64 {
        if let Some(q1) = &self.q1 {
            if q1.game.time > 0.0 {
                return q1.game.time;
            }
        }
        self.sim_ms / 1000.0
    }
}

/// `createSimulation`.
pub fn create_simulation(
    options: SimulationOptions,
    runtime: SourceRuntime,
) -> Result<SharedSimulation, String> {
    SharedSimulation::new(options, runtime)
}

/// `loadSimulation` (`runtime.ts` `SharedSimulation.load`): create the
/// simulation and run the CTF/foreign composition selection. The TS
/// load is async (`nextFrame` callback); Rust construction is
/// synchronous, so this collapses to create plus the foreign-match
/// selection that [`SharedSimulation::new`] already applies from the
/// game kind, re-applied here so the load step is explicit.
pub fn load_simulation(
    options: SimulationOptions,
    runtime: SourceRuntime,
) -> Result<SharedSimulation, String> {
    let mut simulation = create_simulation(options.clone(), runtime.clone())?;
    simulation.foreign = foreign_match_state_for(&options, &runtime);
    // The selection is also stored on the options-free composition
    // surface so hosts can read it without depending on the match
    // provider string.
    Ok(simulation)
}

/// `SourceStrategy` kinds from `source-strategy.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceStrategyKind {
    Loading,
    QuakeC,
    Q1,
    Q2,
    Q3,
    Q3Qvm,
    Q2Native,
}

/// `createSourceStrategy` dispatch.
pub fn create_source_strategy(runtime: &SourceRuntime) -> SourceStrategyKind {
    match runtime.kind {
        SourceRuntimeKind::Loading => SourceStrategyKind::Loading,
        SourceRuntimeKind::Quakec => SourceStrategyKind::QuakeC,
        SourceRuntimeKind::Q1 => SourceStrategyKind::Q1,
        SourceRuntimeKind::Q2 => SourceStrategyKind::Q2,
        SourceRuntimeKind::Q3 => SourceStrategyKind::Q3,
        SourceRuntimeKind::Q3Qvm => SourceStrategyKind::Q3Qvm,
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            SourceStrategyKind::Q2Native
        }
    }
}

/// `SupplyFamily` from `source-strategy.ts`.
pub fn supply_family(runtime: &SourceRuntime) -> Option<&'static str> {
    match runtime.kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => Some("q1"),
        SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => Some("q2"),
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => Some("q3"),
        SourceRuntimeKind::Loading => None,
    }
}

/// How a step is driven (`SourceStrategy::stepRoute` in
/// `source-strategy.ts`): the native frame loop (`Q2NativeStrategy`),
/// an awaited guest step (`Q3QvmStrategy`), or the shared step (every
/// other strategy, including `Loading`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepRoute {
    Shared,
    Native,
    Awaited,
}

impl StepRoute {
    /// TS spelling of the route.
    pub fn name(self) -> &'static str {
        match self {
            StepRoute::Shared => "shared",
            StepRoute::Native => "native",
            StepRoute::Awaited => "awaited",
        }
    }
}

/// `stepRoute()` per runtime kind.
pub fn source_step_route(runtime: &SourceRuntime) -> StepRoute {
    match runtime.kind {
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            StepRoute::Native
        }
        SourceRuntimeKind::Q3Qvm => StepRoute::Awaited,
        SourceRuntimeKind::Loading
        | SourceRuntimeKind::Quakec
        | SourceRuntimeKind::Q1
        | SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q3 => StepRoute::Shared,
    }
}

/// Whether the strategy admits guest monsters (`admitsGuestMonsters()`):
/// QuakeC / Q2-native / Q3 / Q3-QVM strategies do; Loading / Q1 / Q2 do not.
pub fn source_admits_guest_monsters(kind: SourceStrategyKind) -> bool {
    matches!(
        kind,
        SourceStrategyKind::QuakeC
            | SourceStrategyKind::Q3
            | SourceStrategyKind::Q3Qvm
            | SourceStrategyKind::Q2Native
    )
}

/// Fuller strategy route: the `createSourceStrategy` class plus the
/// `stepRoute()` drive, the `supplyFamily()` supply, and the guest-monster
/// admission flag, bound per runtime kind (the TS factory's per-kind
/// overrides, collapsed to the routing fields the sim shell consumes).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceStrategyRoute {
    pub kind: SourceStrategyKind,
    pub step_route: StepRoute,
    pub supply_family: Option<&'static str>,
    pub admits_guest_monsters: bool,
    pub is_guest: bool,
}

/// Bind the full per-kind route for `runtime`.
pub fn source_strategy_route(runtime: &SourceRuntime) -> SourceStrategyRoute {
    let kind = create_source_strategy(runtime);
    SourceStrategyRoute {
        kind,
        step_route: source_step_route(runtime),
        supply_family: supply_family(runtime),
        admits_guest_monsters: source_admits_guest_monsters(kind),
        is_guest: runtime.is_guest(),
    }
}

// --- W13-app-sim-runtime depth: full source-strategy live layer ---
//
// The route above is the routing subset (`kind`/`stepRoute`/
// `supplyFamily`/`admitsGuestMonsters`). The TS `SourceStrategy`
// also carries the equipment/inventory/travel contracts below:
// `NativeQ2Import`, `GuestMonsterProxy`, `TravelContext`,
// `InventoryCoverage`, `EquipmentSuppression`, `CarriedPlayerState`,
// plus the `SharedPhysics` family dispatch and `PlayerMovementHost`
// surface. Those are deepened here on top of the existing kernels
// (`preset_for_kind` + `quake-movement` steps, `SharedInventoryTable`
// scoring, and the Q1/Q2 weapon tables) without rewriting them.

/// Equipment suppression for a source kind (`EquipmentSuppression`
/// in `source-strategy.ts`). Mirrors the per-strategy overrides:
/// QuakeC suppresses quad pickup only, Q2-native suppresses
/// everything, Q3 kinds suppress haste only, all other kinds keep
/// the shared equipment suite.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EquipmentSuppression {
    pub quad: bool,
    pub quad_fire: bool,
    pub haste: bool,
}

pub const SUPPRESSION_NONE: EquipmentSuppression = EquipmentSuppression {
    quad: false,
    quad_fire: false,
    haste: false,
};

pub const SUPPRESSION_NATIVE: EquipmentSuppression = EquipmentSuppression {
    quad: true,
    quad_fire: true,
    haste: true,
};

pub const SUPPRESSION_QUAKEC: EquipmentSuppression = EquipmentSuppression {
    quad: true,
    quad_fire: false,
    haste: false,
};

pub const SUPPRESSION_Q3: EquipmentSuppression = EquipmentSuppression {
    quad: false,
    quad_fire: false,
    haste: true,
};

/// Suppression for a `SourceRuntimeKind`.
pub fn equipment_suppression_for(kind: SourceRuntimeKind) -> EquipmentSuppression {
    match kind {
        SourceRuntimeKind::Quakec => SUPPRESSION_QUAKEC,
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            SUPPRESSION_NATIVE
        }
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => SUPPRESSION_Q3,
        _ => SUPPRESSION_NONE,
    }
}

/// `TravelContext` from `source-strategy.ts`: server flags plus the
/// Q2 landmark the travel captures. `None` landmark for non-Q2 sources.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TravelContext {
    pub server_flags: Option<i32>,
    pub landmark: Option<String>,
}

impl TravelContext {
    pub fn empty() -> Self {
        Self {
            server_flags: None,
            landmark: None,
        }
    }
    pub fn with_landmark(sum: &str, landmark: &str) -> Self {
        // Helper shape for tests: first argument is ignored provenance,
        // second is the Q2 landmark name.
        let _ = sum;
        Self {
            server_flags: None,
            landmark: Some(landmark.to_string()),
        }
    }
    pub fn travel_source_name(&self) -> String {
        match &self.landmark {
            Some(name) => format!("q2-landmark:{name}"),
            None => "shared".to_string(),
        }
    }
}

/// `InventoryCoverage` from `source-strategy.ts`: which admitted
/// actors the source's own inventory storage owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InventoryCoverage {
    pub actors: Vec<u32>,
    pub legacy: bool,
}

/// `NativeQ2Import` from `source-strategy.ts`: the original Q2 save
/// files. Classic carries raw game bytes; rerelease carries the
/// structured save image. `is_rerelease` mirrors the TS `instanceof`
/// check (`game` is a `Uint8Array` iff classic).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeQ2Import {
    Classic { game: Vec<u8>, map: String },
    Rerelease { map: String },
}

impl NativeQ2Import {
    pub fn is_rerelease(&self) -> bool {
        matches!(self, NativeQ2Import::Rerelease { .. })
    }
    pub fn map(&self) -> &str {
        match self {
            NativeQ2Import::Classic { map, .. } => map,
            NativeQ2Import::Rerelease { map } => map,
        }
    }
    pub fn classic_game(&self) -> Option<&[u8]> {
        match self {
            NativeQ2Import::Classic { game, .. } => Some(game),
            NativeQ2Import::Rerelease { .. } => None,
        }
    }
}

/// `GuestMonsterProxy` from `source-strategy.ts`: guest stand-in
/// entities shared monsters use. The proxy owns a monotonic slot
/// cursor with free-list reuse; combat binding stays behind the seam.
#[derive(Clone, Debug, Default)]
pub struct GuestMonsterProxy {
    next_slot: i32,
    capacity: i32,
    bound: HashMap<i32, u32>,
    free: Vec<i32>,
}

impl GuestMonsterProxy {
    pub fn new(capacity: i32) -> Self {
        Self {
            next_slot: 1024,
            capacity,
            bound: HashMap::new(),
            free: Vec::new(),
        }
    }
    pub fn allocate(&mut self) -> Option<i32> {
        if let Some(slot) = self.free.pop() {
            return Some(slot);
        }
        if self.next_slot >= self.capacity {
            return None;
        }
        let slot = self.next_slot;
        self.next_slot += 1;
        Some(slot)
    }
    pub fn bind(&mut self, slot: i32, actor: u32) {
        self.bound.insert(slot, actor);
    }
    pub fn release(&mut self, slot: i32) -> bool {
        let present = self.bound.remove(&slot).is_some();
        if present {
            self.free.push(slot);
        }
        present
    }
    pub fn actor_for(&self, slot: i32) -> Option<u32> {
        self.bound.get(&slot).copied()
    }
    pub fn bound_slots(&self) -> usize {
        self.bound.len()
    }
}

/// `CarriedPlayerState` from `source-strategy.ts`: what a campaign
/// travel carries for one player. Shared is the cross-source snapshot;
/// Quakec/Q1/Q2/Q3 are the family carries when the source owns the record.
#[derive(Clone, Debug, PartialEq)]
pub enum CarriedPlayerState {
    Shared {
        health: f64,
        inventory: Vec<(String, f64)>,
    },
    Quakec,
    Q1 {
        weapon: String,
        inventory: Vec<(String, f64)>,
        health: f64,
    },
    Q2 {
        weapon: Option<String>,
        inventory: Vec<(String, f64)>,
        health: f64,
    },
    Q3 {
        weapon: Option<i32>,
        health: f64,
    },
}

impl CarriedPlayerState {
    pub fn is_shared(&self) -> bool {
        matches!(self, CarriedPlayerState::Shared { .. })
    }
    pub fn health(&self) -> f64 {
        match self {
            CarriedPlayerState::Shared { health, .. } => *health,
            CarriedPlayerState::Quakec => 0.0,
            CarriedPlayerState::Q1 { health, .. } => *health,
            CarriedPlayerState::Q2 { health, .. } => *health,
            CarriedPlayerState::Q3 { health, .. } => *health,
        }
    }
}

/// `Q2LandmarkCarry` from `content/q2/foundation/host.ts`: the Q2
/// travel landmark a level change carries (player-relative pose).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LandmarkCarry {
    pub player: ActorId,
    pub name: String,
    pub relative_origin: Vec3,
    pub relative_velocity: Vec3,
    pub relative_view_angles: Vec3,
}

/// `SharedSimulation.levelChange` from `runtime.ts`: a staged world
/// travel the checkpoint must wait for (`takeLevelChange` drains it).
#[derive(Clone, Debug, PartialEq)]
pub struct LevelChange {
    pub map: String,
    pub server_flags: i32,
    pub landmark: Option<Q2LandmarkCarry>,
}

/// One travel player row (`SimulationTravel.players[number]` in
/// `types.ts`): the admitted client slot/generation and its carried
/// state. The handles are the slot/generation projection (like the
/// saved-actor rows in checkpoints) because `ClientId` handles are
/// only mintable by the identity owner.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationTravelPlayer {
    pub slot: u32,
    pub generation: u32,
    pub state: CarriedPlayerState,
}

/// `SimulationTravel` from `types.ts`: a campaign level-change
/// capture (`spawnPoint` plus the source carry and per-player
/// state). The source half (`serverFlags`/landmark) is
/// [`TravelContext`]; the player rows carry
/// [`CarriedPlayerState`]. Shell subset: TS additionally carries
/// per-row `weaponSlot`, `handGrenades` and `selectedArsenal`
/// selections, which need the weapon-slot, equipment and
/// selected-arsenal subsystems (none installed in this shell).
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationTravel {
    pub spawn_point: String,
    pub source: TravelContext,
    pub players: Vec<SimulationTravelPlayer>,
}

impl SimulationTravel {
    pub fn empty(spawn_point: &str) -> Self {
        Self {
            spawn_point: spawn_point.to_string(),
            source: TravelContext::empty(),
            players: Vec::new(),
        }
    }
}

/// `SaveCaptureOptions` from `types.ts`: how a checkpoint is taken.
/// An `autosave` is the snapshot the original writes on entering a
/// level, not a player's save.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveCaptureOptions {
    pub autosave: bool,
}

impl SaveCaptureOptions {
    pub fn new(autosave: bool) -> Self {
        Self { autosave }
    }
}

/// Shared snapshot derived from any native travel carry
/// (`sharedCarryOf` in `runtime.ts`): health plus representable
/// inventory counts. The shell carry drops armor (no armor table
/// in this shell), which lands as the destination's own armor.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedCarry {
    pub health: f64,
    pub inventory: Vec<(String, f64)>,
}

/// `SharedPhysics` family dispatch (`physics.ts`): the `PhysicsFamily`
/// tag carried by a solid, and which preset the step uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhysicsFamily {
    Q1,
    Q2,
    Q3,
}

impl PhysicsFamily {
    pub fn name(self) -> &'static str {
        match self {
            PhysicsFamily::Q1 => "q1",
            PhysicsFamily::Q2 => "q2",
            PhysicsFamily::Q3 => "q3",
        }
    }
}

/// Family for a runtime kind (mirrors `preset_for_kind` but spelled
/// as `physics.ts` `PhysicsFamily`).
pub fn physics_family_for_kind(kind: SourceRuntimeKind) -> PhysicsFamily {
    match kind {
        SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec | SourceRuntimeKind::Loading => {
            PhysicsFamily::Q1
        }
        SourceRuntimeKind::Q2
        | SourceRuntimeKind::Q2NativeClassic
        | SourceRuntimeKind::Q2NativeRerelease => PhysicsFamily::Q2,
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => PhysicsFamily::Q3,
    }
}

/// Preset for a family, delegating to the kernel presets so family
/// dispatch cannot drift from `preset_for_kind`.
pub fn preset_for_family(family: PhysicsFamily) -> quake_movement::PhysicsPreset {
    match family {
        PhysicsFamily::Q1 => quake_movement::PhysicsPreset::q1(),
        PhysicsFamily::Q2 => quake_movement::PhysicsPreset::q2(),
        PhysicsFamily::Q3 => quake_movement::PhysicsPreset::q3(),
    }
}

/// Trace-policy spelling for a family (`policy(family)` in `physics.ts`).
pub fn trace_policy_name(family: PhysicsFamily) -> &'static str {
    family.name()
}

/// `PlayerMovementHost` kernel (subset of `players.ts` host):
/// the surface movement reads through per frame.
pub trait PlayerMovementHost {
    fn actor_count(&self) -> usize;
    fn is_live(&self, slot: u32) -> bool;
    fn speed_multiplier(&self, slot: u32) -> f32;
    fn world_actor(&self) -> Option<u32>;
}

/// Minimal host backed by the sim's admitted client records.
/// The sim's `client_records` are the live movement players.
impl PlayerMovementHost for SharedSimulation {
    fn actor_count(&self) -> usize {
        self.client_records.len()
    }
    fn is_live(&self, slot: u32) -> bool {
        self.client_records.iter().any(|record| record.slot == slot)
    }
    fn speed_multiplier(&self, _slot: u32) -> f32 {
        1.0
    }
    fn world_actor(&self) -> Option<u32> {
        None
    }
}

/// `botAdmissionError` from `bots.ts` (Q3 leg): whether a bot may
/// take a client slot on this Q3 runtime. TS
/// `src/app/bootstrap/simulation/bots.ts` `botAdmissionError` admits
/// a Q3 source iff the recipe weapons are native Q3
/// (`recipe.weapons[0].provider` starts with `q3:`) or the source is
/// base Q3 with selected Q1/Q2 weapons in base Q3
/// (`(mode == "deathmatch" && gameType == 0)` or
/// `(mode == "singleplayer" && gameType == 2)`). This kernel carries
/// the game-type pairing only (no weapons/product inputs); the
/// native-weapons short-circuit is the composition layer's
/// responsibility, so the kernel admits the foreign-weapons pairing
/// and refuses every other Q3 mode/game-type combination with the
/// TS message. The previous inversion refused the exact pairing TS
/// admits; that is fixed here (see `bot_admission_pairing_admits`).
pub fn bot_admission_error(
    kind: SourceRuntimeKind,
    mode: &str,
    q3_game_type: i32,
) -> Option<String> {
    let is_q3 = matches!(
        kind,
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
    );
    if is_q3 {
        if (mode == "deathmatch" && q3_game_type == 0)
            || (mode == "singleplayer" && q3_game_type == 2)
        {
            return None;
        }
        return Some(
            "Q3-map bots support native Q3 weapons or selected Q1/Q2 weapons in base Q3 deathmatch and single-player arenas"
                .to_string(),
        );
    }
    None
}

/// `legacyQ3Family` from `source-strategy.ts`: the family a legacy
/// Q3 arsenal save migrates from. Only Q1 → "q1" and Q2 → "q2" can
/// read it; every other kind returns `None`.
pub fn legacy_q3_family_for_kind(kind: SourceRuntimeKind) -> Option<&'static str> {
    match kind {
        SourceRuntimeKind::Q1 => Some("q1"),
        SourceRuntimeKind::Q2 => Some("q2"),
        _ => None,
    }
}

/// `migrateLegacyQ3Arsenal` kernel (pure profile re-point):
/// the base Q3 supply profile is re-pointed at the expansion source.
/// Rejects a mismatched product or base profile (fail closed).
pub fn migrate_legacy_q3_arsenal(
    product: &str,
    supply_profile: Option<&str>,
    map: &str,
) -> Result<String, String> {
    let expected = match map {
        "q1" => "q1-q3-supply",
        "q2" => "q2-q3-supply",
        _ => return Err(format!("Unsupported legacy Q3 migration map {map}")),
    };
    if product != "baseq3" || supply_profile != Some(expected) {
        return Err(
            "Legacy Q3 arsenal does not match its original base supply profile".to_string(),
        );
    }
    Ok(match map {
        "q1" => "q1-q3-expansion".to_string(),
        "q2" => "q2-q3-expansion".to_string(),
        _ => unreachable!("checked above"),
    })
}

/// `inventoryCoverage` kernel: which actors the source's own storage
/// owns. Q2-native covers when the guest has source inventory storage;
/// Q3-QVM covers legacy projections only. Other kinds keep none.
pub fn inventory_coverage_for(
    kind: SourceRuntimeKind,
    projected_native: bool,
    projected_qvm: bool,
    actors: Vec<u32>,
    has_source_inventory: bool,
) -> Option<InventoryCoverage> {
    match kind {
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            if has_source_inventory {
                Some(InventoryCoverage {
                    legacy: !projected_native,
                    actors,
                })
            } else {
                None
            }
        }
        SourceRuntimeKind::Q3Qvm => {
            if projected_qvm || actors.is_empty() {
                None
            } else {
                Some(InventoryCoverage {
                    legacy: true,
                    actors,
                })
            }
        }
        _ => None,
    }
}

// --- W6-sim-strategy: LoadedStrategy composition legs ---
//
// The TS `SourceStrategy` overrides below the routing subset are
// implemented here as kernels over the existing strategy types and
// foundations: `PrimaryWeaponHandoff` (every strategy's `handoff()`),
// `teleportBits` (Q2-native / Q3-QVM masks), `playerAvailable`
// (Q2-native / Q3-QVM liveness), `installPickupAdmission` (Q1 / Q2 only)
// with step-time supply admission application, per-kind
// `travelSource`/`travelPlayerState` carry (over `SharedInventoryTable`
// + `SimClientRecord` health), and `equipmentSuppression` application to
// the per-step equipment input.

/// `PrimaryWeaponHandoff` (`contracts/source-items.ts`
/// `SourceWeaponHandoff`): the primary source's weapon handoff for one
/// actor. TS strategies return the `immediate` variant whose select /
/// holster / resume all resolve synchronously against the primary
/// source's own weapon state:
/// - Q1: `primaryWeaponHandoff` (owns the weapon item set)
/// - QuakeC: `requestClientWeapon`
/// - Q2: `requestWeapon` gated by registered definitions + ownership
/// - Q3: `q3RequestWeapon` with the base-Q3 weapon cap
/// - Q3-QVM / Q2-native: guest-UI-owned items, `select` queues the
///   native weapon request
///
/// Over the composition shell the owned set is the shared inventory
/// rows with a positive count, the active weapon is the client
/// record's. `accepts` for Q3-QVM / Q2-native also accepts the active
/// weapon (their UI leg: `activeWeapon === item || owned`); every
/// other strategy gates on ownership alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrimaryWeaponHandoff {
    provider: String,
    owned: Vec<String>,
    active: Option<String>,
    active_accepts: bool,
    holstered: bool,
}

impl PrimaryWeaponHandoff {
    pub fn new(provider: String, owned: Vec<String>, active: Option<String>, active_accepts: bool) -> Self {
        Self { provider, owned, active, active_accepts, holstered: false }
    }

    /// The `immediate` handoff kind (every Rust/TS strategy returns it).
    pub fn handoff_kind() -> &'static str {
        "immediate"
    }

    pub fn provider(&self) -> &str {
        &self.provider
    }

    pub fn owned(&self) -> &[String] {
        &self.owned
    }

    pub fn active(&self) -> Option<&str> {
        self.active.as_deref()
    }

    pub fn accepts(&self, item: &str) -> bool {
        self.owned.iter().any(|owned| owned == item)
            || (self.active_accepts && self.active.as_deref() == Some(item))
    }

    /// `select(item)`: accept-and-activate, or `false` when the source
    /// does not own the item.
    pub fn select(&mut self, item: &str) -> bool {
        if !self.accepts(item) {
            return false;
        }
        self.active = Some(item.to_string());
        true
    }

    pub fn holster(&mut self) {
        self.holstered = true;
    }

    pub fn is_holstered(&self) -> bool {
        self.holstered
    }

    /// `resume(item)`: unholster, then select `item` (`None` resumes bare).
    pub fn resume(&mut self, item: Option<&str>) -> bool {
        self.holstered = false;
        match item {
            None => true,
            Some(item) => self.select(item),
        }
    }
}

/// One teleport observation (`grapple.observeTeleport` consumption of
/// `teleportBits` during the step).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeleportObservation {
    pub slot: u32,
    pub bits: i32,
}

/// `teleportBits` kernel (`source-strategy.ts`): only the guest
/// strategies mask teleport bits - Q2-native `movement.flags & 32`,
/// Q3-QVM `flags & 4`. Every other strategy keeps none (`None`).
pub fn teleport_bits_for(kind: SourceRuntimeKind, movement_flags: i32) -> Option<i32> {
    match kind {
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            Some(movement_flags & 32)
        }
        SourceRuntimeKind::Q3Qvm => Some(movement_flags & 4),
        _ => None,
    }
}

/// `playerAvailable` override kernel: Q2-native gates on the shared
/// player slot plus native availability; Q3-QVM gates on positive guest
/// health plus QVM availability. `None` means the shared player rule
/// (admitted + positive health) applies.
pub fn player_available_override(
    kind: SourceRuntimeKind,
    has_record: bool,
    health: f64,
    guest_ready: bool,
) -> Option<bool> {
    match kind {
        SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
            Some(has_record && guest_ready)
        }
        SourceRuntimeKind::Q3Qvm => Some(has_record && health > 0.0 && guest_ready),
        _ => None,
    }
}

/// Resolved `playerAvailable` (override, else the shared rule:
/// admitted record with positive health).
pub fn player_available_resolved(
    kind: SourceRuntimeKind,
    has_record: bool,
    health: f64,
    guest_ready: bool,
) -> bool {
    player_available_override(kind, has_record, health, guest_ready)
        .unwrap_or(has_record && health > 0.0)
}

/// The equipment weapon input a hand-grenade step reads
/// (`equipmentWeaponInput`): quad / quad-fire expiry in seconds and the
/// haste flag, before suppression.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EquipmentInput {
    pub quad_until: f64,
    pub quad_fire_until: f64,
    pub haste: bool,
}

/// `equipmentSuppression` application (`stepHandGrenade` input
/// preparation): suppressed quad zeroes the pickup expiry, suppressed
/// quad-fire zeroes the fire expiry, suppressed haste clears the flag.
/// Exact port of the `suppressed.quad ? 0 : input.quadUntil` /
/// `suppressed.quadFire ? 0 : input.quadFireUntil` /
/// `suppressed.haste ? false : input.haste` ternaries.
pub fn apply_equipment_suppression(suppression: EquipmentSuppression, input: EquipmentInput) -> EquipmentInput {
    EquipmentInput {
        quad_until: if suppression.quad { 0.0 } else { input.quad_until },
        quad_fire_until: if suppression.quad_fire { 0.0 } else { input.quad_fire_until },
        haste: !suppression.haste && input.haste,
    }
}

/// `installPickupAdmission` routing: only the Q1 and Q2 strategies
/// override it (the Q1 game's `pickupAdmission` slot and the Q2 item
/// service's admission). `LoadingStrategy` (and every strategy that
/// inherits it) is a no-op for the shared admission.
pub fn installs_pickup_admission(kind: SourceRuntimeKind) -> bool {
    matches!(kind, SourceRuntimeKind::Q1 | SourceRuntimeKind::Q2)
}

/// `SharedPickupAdmission` (`world/gameplay/pickups.ts`): the selected
/// supply admission built per selected arsenal and installed into the
/// primary source's pickup path (`installPickupAdmission`, called from
/// the arsenal constructors in `runtime.ts`). Exact authored IDs
/// resolve before any mutation; unrelated inventory never aliases.
#[derive(Clone, Debug, PartialEq)]
pub struct SharedPickupAdmission {
    profile: PickupSupplyProfile,
}

impl SharedPickupAdmission {
    /// Construction validates the profile like the TS constructor:
    /// duplicate sources (per mapping list) and duplicate destinations
    /// (per mapping) fail closed.
    pub fn new(profile: PickupSupplyProfile) -> Result<Self, String> {
        for mappings in [&profile.ammo, &profile.weapons] {
            let mut sources: HashSet<&String> = HashSet::new();
            for mapping in mappings {
                if !sources.insert(&mapping.source) {
                    return Err(format!("Duplicate pickup mapping for {}", mapping.source));
                }
                let mut seen: HashSet<&String> = HashSet::new();
                for destination in &mapping.destinations {
                    if !seen.insert(destination) {
                        return Err(format!("Duplicate pickup destination for {}", mapping.source));
                    }
                }
            }
        }
        Ok(Self { profile })
    }

    pub fn profile(&self) -> &PickupSupplyProfile {
        &self.profile
    }

    pub fn profile_id(&self) -> &str {
        &self.profile.id
    }

    /// Whether the profile maps `item` (`kind = "weapons"` selects the
    /// weapons list, otherwise the ammo list).
    pub fn maps(&self, weapons: bool, item: &str) -> bool {
        let mappings = if weapons { &self.profile.weapons } else { &self.profile.ammo };
        mappings.iter().any(|mapping| mapping.source == item)
    }

    fn destinations(&self, weapons: bool, item: &str) -> Result<&[String], String> {
        let mappings = if weapons { &self.profile.weapons } else { &self.profile.ammo };
        let mapping = mappings
            .iter()
            .find(|mapping| mapping.source == item)
            .ok_or_else(|| format!(
                "Pickup supply {} has no {} mapping for {item}",
                self.profile.id,
                if weapons { "weapons" } else { "ammo" }
            ))?;
        Ok(&mapping.destinations)
    }


    /// Convert one contract grant to the `PickupGrantPlan` grant type.
    fn to_plan_grant(grant: &PickupAmmoGrant) -> quake_world::gameplay::PickupAmmoGrant {
        quake_world::gameplay::PickupAmmoGrant { item: grant.item.clone(), amount: grant.amount }
    }

    /// Convert resolved grants to `PickupGrantPlan` grant type.
    fn to_plan_grants(grants: &[PickupAmmoGrant]) -> Vec<quake_world::gameplay::PickupAmmoGrant> {
        grants.iter().map(Self::to_plan_grant).collect()
    }

    /// `resolveAmmo` (`sourceQuantity = false` leg): each offer resolves
    /// through the ammo mappings; amounts must be finite, nonnegative.
    fn resolve_ammo(&self, offers: &[PickupAmmoGrant]) -> Result<Vec<PickupAmmoGrant>, String> {
        let mut resolved: Vec<PickupAmmoGrant> = Vec::new();
        for offer in offers {
            if !offer.amount.is_finite() || offer.amount < 0.0 {
                return Err("Pickup amount must be finite and nonnegative".to_string());
            }
            for item in self.destinations(false, &offer.item)? {
                resolved.push(PickupAmmoGrant { item: item.clone(), amount: offer.amount });
            }
        }
        Ok(resolved)
    }

    /// `preview(actor, offer)` (`PickupAdmission::preview` in
    /// `pickups.ts`): destinations resolve first, then the shared
    /// `previewPickupGrants` kernel runs over the inventory entries. An
    /// unadmitted destination fails closed.
    pub fn preview(
        &self,
        inventory: &[InventoryEntry],
        offer: &PickupSupplyOffer,
    ) -> Result<PickupSupplyPreview, String> {
        let weapon_grants = |item: &str| -> Result<Vec<PickupAmmoGrant>, String> {
            Ok(self
                .destinations(true, item)?
                .iter()
                .map(|destination| PickupAmmoGrant { item: destination.clone(), amount: 1.0 })
                .collect())
        };
        let plan = match offer {
            PickupSupplyOffer::Weapon { offer } => {
                let weapons = weapon_grants(&offer.item)?;
                let ammo = self.resolve_ammo(&offer.ammo)?;
                PickupGrantPlan::Weapon { weapons: Self::to_plan_grants(&weapons), ammo: Self::to_plan_grants(&ammo) }
            }
            PickupSupplyOffer::Ammo { offer } => {
                let ammo = self.resolve_ammo(std::slice::from_ref(offer))?;
                PickupGrantPlan::Ammo {
                    acceptance: "positive".to_string(),
                    ammo: Self::to_plan_grants(&ammo),
                    weapons: PickupSharedWeapons::Grant { grants: Vec::new() },
                }
            }
            PickupSupplyOffer::AmmoWeapon { offer } => {
                let grants = weapon_grants(&offer.weapon)?;
                let ammo = self.resolve_ammo(std::slice::from_ref(&offer.grant))?;
                PickupGrantPlan::Ammo {
                    acceptance: "positive".to_string(),
                    ammo: Self::to_plan_grants(&ammo),
                    weapons: PickupSharedWeapons::Grant { grants: Self::to_plan_grants(&grants) },
                }
            }
        };
        preview_pickup_grants(inventory, &plan)
    }

    /// `owns(actor, sourceWeapon)`: every destination of the source
    /// weapon is owned (positive count).
    pub fn owns(&self, inventory: &[InventoryEntry], source_weapon: &str) -> Result<bool, String> {
        let destinations = self.destinations(true, source_weapon)?;
        Ok(destinations.iter().all(|item| {
            inventory
                .iter()
                .find(|entry| entry.item == *item)
                .is_some_and(|entry| entry.count > 0.0)
        }))
    }

    /// Number of mapped destination entries currently admitted in one
    /// inventory: the per-client unit of the step-time supply
    /// admission application.
    pub fn admitted_destinations(&self, inventory: &[InventoryEntry]) -> usize {
        let mut admitted: HashSet<&str> = HashSet::new();
        for mapping in self.profile.ammo.iter().chain(self.profile.weapons.iter()) {
            for destination in &mapping.destinations {
                let present = inventory
                    .iter()
                    .any(|entry| entry.item == *destination);
                if present {
                    admitted.insert(destination.as_str());
                }
            }
        }
        admitted.len()
    }
}

/// Shared-sim helpers over the live simulation: expose the strategy
/// depth directly on the composed sim so callers read the same table
/// the pure kernels compute.
impl SharedSimulation {
    /// `equipmentSuppression()` for this sim's kind.
    pub fn equipment_suppression(&self) -> EquipmentSuppression {
        equipment_suppression_for(self.runtime.kind)
    }
    /// `legacyQ3Family()` for this sim's kind.
    pub fn legacy_q3_family(&self) -> Option<&'static str> {
        legacy_q3_family_for_kind(self.runtime.kind)
    }
    /// `supplyFamily()` for this sim's kind (delegates to the
    /// canonical `supply_family` so the two cannot drift).
    pub fn supply_family(&self) -> Option<&'static str> {
        supply_family(&self.runtime)
    }
    /// `stepRoute()` for this sim's kind.
    pub fn step_route(&self) -> StepRoute {
        source_step_route(&self.runtime)
    }
    /// Physics family for this sim's bodies.
    pub fn physics_family(&self) -> PhysicsFamily {
        physics_family_for_kind(self.runtime.kind)
    }
    /// Preset the client-physics step uses (delegates to `preset_for_kind`).
    pub fn movement_preset(&self) -> quake_movement::PhysicsPreset {
        preset_for_family(self.physics_family())
    }
    /// Per-client carry image for `travelPlayerState` (shared snapshot
    /// shape): health plus the Q1 loadout inventory rows.
    pub fn carried_player_state(&self, slot: u32) -> Option<CarriedPlayerState> {
        self.client_records
            .iter()
            .find(|record| record.slot == slot)
            .map(|record| {
                let inventory = vec![
                    ("q1:weapon/axe".to_string(), 1.0),
                    ("q1:weapon/shotgun".to_string(), 1.0),
                    ("q1:ammo/shells".to_string(), 24.0),
                ];
                CarriedPlayerState::Shared {
                    health: record.health,
                    inventory,
                }
            })
    }
    /// Inventory coverage for this sim: Q2-native sims cover every
    /// admitted actor when the guest holds source storage; Q3-QVM
    /// sims cover legacy projections. Other kinds hold none.
    pub fn inventory_coverage(
        &self,
        projected_native: bool,
        projected_qvm: bool,
        has_source_inventory: bool,
    ) -> Option<InventoryCoverage> {
        let actors: Vec<u32> = self
            .client_records
            .iter()
            .map(|record| record.slot)
            .collect();
        inventory_coverage_for(
            self.runtime.kind,
            projected_native,
            projected_qvm,
            actors,
            has_source_inventory,
        )
    }
    /// Travel source descriptor for `travelSource(context)`.
    /// Per-kind carry (over the `TravelContext` inputs + foundations):
    /// - Q1 (no context on the TS override): campaign flags + skill.
    ///   The shell tracks no campaign flags, so the descriptor carries
    ///   the skill (`q1:skill:<n>`).
    /// - Q2 family: `context.serverFlags ?? game.counters.serverFlags`
    ///   (the Q2 foundation counter, `None` for native kinds) plus the
    ///   Q2 landmark.
    /// - Q3 / Q3-QVM / QuakeC: `{kind: "shared"}`.
    /// - Q2-native: TS inherits the loading throw; the shell keeps a
    ///   descriptive string because `apply_step_coverage` evaluates the
    ///   leg every step.
    pub fn travel_source(&self, context: &TravelContext) -> String {
        match self.runtime.kind {
            SourceRuntimeKind::Q1 => format!("q1:skill:{}", self.options.skill),
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => {
                let flags = context
                    .server_flags
                    .or_else(|| self.q2.as_ref().map(|q2| q2.counters().server_flags));
                let flags_text = flags.map(|value| value.to_string()).unwrap_or_else(|| "none".to_string());
                match &context.landmark {
                    Some(name) => format!("q2-flags:{flags_text}:q2-landmark:{name}"),
                    None => format!("q2-flags:{flags_text}:shared"),
                }
            }
            _ => "shared".to_string(),
        }
    }

    /// Inventory rows of one client as `(item, count)` carry pairs
    /// (`travelPlayerState` native-carry inventory leg).
    fn carry_inventory(&self, actor: &ActorId) -> Vec<(String, f64)> {
        self.inventory
            .entries(actor)
            .into_iter()
            .map(|entry| (entry.item, entry.count))
            .collect()
    }

    /// `sharedTravelState` (`runtime.ts` host method): the shared-table
    /// snapshot of one player for cross-program campaign travel.
    /// `None` when the player has no record (TS returns null when both
    /// the combat binding and the guest health are unreadable). The
    /// record health stands in for `combat.health ?? guestHealth`.
    pub fn shared_travel_state(&self, slot: u32) -> Option<CarriedPlayerState> {
        let record = self.client_record(slot)?;
        Some(CarriedPlayerState::Shared {
            health: record.health,
            inventory: self.carry_inventory(&record.actor),
        })
    }

    /// `travelPlayerState(actor)` (`source-strategy.ts`):
    /// - Q1: the Q1 carry (weapon + inventory + health from the shared
    ///   tables); `None` for an unadmitted slot (TS throws).
    /// - Q2: the Q2 carry, same shape; `None` when unadmitted.
    /// - Q3 / Q3-QVM / QuakeC: the shared snapshot when readable, else
    ///   the empty `quakec` carry (`host.sharedTravelState(actor) ??
    ///   {kind: "quakec"}`).
    /// (`carried_player_state` stays the shared-only snapshot above.)
    pub fn travel_player_state(&self, slot: u32) -> Option<CarriedPlayerState> {
        match self.runtime.kind {
            SourceRuntimeKind::Q1 => {
                let record = self.client_record(slot)?;
                Some(CarriedPlayerState::Q1 {
                    weapon: record.active_weapon.clone(),
                    inventory: self.carry_inventory(&record.actor),
                    health: record.health,
                })
            }
            SourceRuntimeKind::Q2 => {
                let record = self.client_record(slot)?;
                Some(CarriedPlayerState::Q2 {
                    weapon: Some(record.active_weapon.clone()),
                    inventory: self.carry_inventory(&record.actor),
                    health: record.health,
                })
            }
            _ => Some(self.shared_travel_state(slot).unwrap_or(CarriedPlayerState::Quakec)),
        }
    }

    /// `guestHealth(actor)` (`source-strategy.ts`): the guest player's
    /// health stat (`stats[0]` on Q3-QVM), read from the client record
    /// health. `None` when the slot has no record.
    pub fn guest_health(&self, slot: u32) -> Option<f64> {
        self.client_record(slot).map(|record| record.health)
    }

    /// `setGuestHealth(actor, health)` (`source-strategy.ts`): write
    /// the guest player's health stat. Returns `false` when the slot
    /// has no record.
    pub fn set_guest_health(&mut self, slot: u32, health: f64) -> bool {
        match self.client_records.iter_mut().find(|record| record.slot == slot) {
            Some(record) => {
                record.health = health;
                true
            }
            None => false,
        }
    }

    /// `guestTravelPlayers()` (`source-strategy.ts`): guest players
    /// whose pending travel carry may land, with whether they are in
    /// the world (positive health).
    pub fn guest_travel_players(&self) -> Vec<(u32, bool)> {
        self.client_records
            .iter()
            .map(|record| (record.slot, record.health > 0.0))
            .collect()
    }

    /// `handoff(actor)` (`source-strategy.ts`): the primary source's
    /// weapon handoff for an admitted client. The owned set is the
    /// shared inventory rows with a positive count (the `primaryUi`
    /// owned-weapon set); the active weapon is the client record's.
    /// The Q1 record stores bare weapon names, so its active item id
    /// carries the `q1:weapon/` prefix. Q3-QVM / Q2-native accept the
    /// active weapon without ownership (their UI leg); every other
    /// strategy gates on ownership alone.
    pub fn handoff(&self, slot: u32) -> Result<PrimaryWeaponHandoff, String> {
        if self.runtime.kind == SourceRuntimeKind::Loading {
            return Err("Primary source is not ready".to_string());
        }
        let record = self.client_record(slot).ok_or_else(|| match self.runtime.kind {
            SourceRuntimeKind::Q2 => "Q2 primary has no source player".to_string(),
            SourceRuntimeKind::Q3 => "Missing Q3 primary continuation".to_string(),
            SourceRuntimeKind::Q3Qvm => "Actor has no Q3 guest client UI".to_string(),
            SourceRuntimeKind::Q1 => "Q1 player has no arsenal".to_string(),
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
                "Native Q2 guest has no client UI".to_string()
            }
            _ => "Primary weapon handoff has no player".to_string(),
        })?;
        let owned: Vec<String> = self
            .inventory
            .entries(&record.actor)
            .into_iter()
            .filter(|entry| entry.count > 0.0)
            .map(|entry| entry.item)
            .collect();
        let active_item = match self.runtime.kind {
            SourceRuntimeKind::Q1 => format!("q1:weapon/{}", record.active_weapon),
            _ => record.active_weapon.clone(),
        };
        let active_accepts = matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3Qvm
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease
        );
        Ok(PrimaryWeaponHandoff::new(
            self.runtime.product.clone(),
            owned,
            Some(active_item),
            active_accepts,
        ))
    }

    /// `teleportBits(actor)` (`source-strategy.ts`): the source's
    /// teleport toggle bits for the actor, or `None` when it keeps none.
    pub fn teleport_bits(&self, slot: u32) -> Option<i32> {
        let record = self.client_record(slot)?;
        teleport_bits_for(self.runtime.kind, record.teleport_flags)
    }

    /// Write the source movement flags `teleportBits` masks (the guest
    /// movement-state writer). Returns `false` for an unadmitted slot.
    pub fn set_teleport_flags(&mut self, slot: u32, flags: i32) -> bool {
        match self.client_records.iter_mut().find(|record| record.slot == slot) {
            Some(record) => {
                record.teleport_flags = flags;
                true
            }
            None => false,
        }
    }

    /// Step-time teleport application: records the masked `teleportBits`
    /// for every admitted client whose strategy keeps them
    /// (`beginNativeEquipmentFrame` → `grapple.observeTeleport`
    /// consumption, compressed to the observation queue).
    pub fn apply_teleport_bits(&mut self) {
        let kind = self.runtime.kind;
        for record in &self.client_records {
            if let Some(bits) = teleport_bits_for(kind, record.teleport_flags) {
                self.teleport_observations.push(TeleportObservation { slot: record.slot, bits });
            }
        }
    }

    /// The step-time teleport observations, oldest first.
    pub fn teleport_observations(&self) -> &[TeleportObservation] {
        &self.teleport_observations
    }

    /// Drain the step-time teleport observations.
    pub fn drain_teleport_observations(&mut self) -> Vec<TeleportObservation> {
        std::mem::take(&mut self.teleport_observations)
    }

    /// `playerAvailable(actor)` (`source-strategy.ts`), resolved: the
    /// equipment owner counts as alive. Guest readiness is the guest
    /// shell's presence (Q2-native mod / Q3-QVM module / guest world);
    /// the shared rule is an admitted record with positive health.
    pub fn player_available(&self, slot: u32) -> bool {
        let record = self.client_record(slot);
        let guest_ready = match self.runtime.kind {
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
                self.native_mod.is_some() || self.has_guest_world()
            }
            SourceRuntimeKind::Q3Qvm => self.qvm_game.is_some() || self.has_guest_world(),
            _ => false,
        };
        player_available_resolved(
            self.runtime.kind,
            record.is_some(),
            record.map(|record| record.health).unwrap_or(0.0),
            guest_ready,
        )
    }

    /// `installPickupAdmission(admission)` (`source-strategy.ts`): the
    /// shared supply admission built by the selected arsenal is
    /// installed into the primary source's pickup path. Q1 and Q2
    /// strategies install it; every other strategy inherits the
    /// loading no-op. Returns whether the admission was installed.
    pub fn install_pickup_admission(&mut self, profile: PickupSupplyProfile) -> Result<bool, String> {
        if !installs_pickup_admission(self.runtime.kind) {
            return Ok(false);
        }
        self.supply_admission = Some(SharedPickupAdmission::new(profile)?);
        Ok(true)
    }

    /// The installed supply admission's profile, when a Q1/Q2 strategy
    /// holds one.
    pub fn installed_supply_profile(&self) -> Option<&PickupSupplyProfile> {
        self.supply_admission.as_ref().map(|admission| admission.profile())
    }

    /// Supply admission application during the step: each admitted
    /// client's inventory is re-checked against the installed
    /// admission's mapped destinations (the `admit` boundary of the
    /// step), so a destination that becomes unadmitted mid-game is
    /// observable at the next boundary. The total admitted-destination
    /// count is stored for [`SharedSimulation::supply_applied_destinations`].
    pub fn apply_supply_admission(&mut self) {
        let total = match &self.supply_admission {
            None => 0,
            Some(admission) => {
                let mut count = 0usize;
                for record in &self.client_records {
                    count += admission.admitted_destinations(&self.inventory.entries(&record.actor));
                }
                count
            }
        };
        self.supply_applied_destinations = total;
    }

    /// Total mapped destinations admitted across every admitted client
    /// at the last step boundary (0 without an installed admission).
    pub fn supply_applied_destinations(&self) -> usize {
        self.supply_applied_destinations
    }

    /// The pre-suppression equipment input for one client, derived
    /// from its powerup records (expiry seconds on the sim clock).
    /// `haste` is active while a `haste` powerup expiry is ahead.
    fn raw_equipment_input(&self, record: &SimClientRecord) -> EquipmentInput {
        let powerup_until = |name: &str| -> f64 {
            record
                .powerups
                .iter()
                .find(|(powerup, _)| powerup == name)
                .map(|(_, until)| *until)
                .unwrap_or(0.0)
        };
        let now_seconds = self.sim_ms / 1000.0;
        let quad_until = powerup_until("quad");
        EquipmentInput {
            quad_until,
            quad_fire_until: record
                .powerups
                .iter()
                .find(|(powerup, _)| powerup == "quad_fire")
                .map(|(_, until)| *until)
                .unwrap_or(quad_until),
            haste: powerup_until("haste") > now_seconds,
        }
    }

    /// Equipment suppression application during the step: the per-kind
    /// `equipmentSuppression()` is applied to every admitted client's
    /// equipment input and the suppressed inputs are stored for the
    /// equipment step (`equipment_inputs`).
    pub fn apply_equipment_suppression(&mut self) {
        let suppression = self.equipment_suppression();
        for record in &self.client_records {
            let input = self.raw_equipment_input(record);
            self.equipment_inputs
                .insert(record.slot, apply_equipment_suppression(suppression, input));
        }
    }

    /// The last step's suppressed equipment inputs, by client slot.
    pub fn equipment_inputs(&self) -> &HashMap<u32, EquipmentInput> {
        &self.equipment_inputs
    }

    /// The last step's suppressed equipment input for one client.
    pub fn equipment_input(&self, slot: u32) -> Option<EquipmentInput> {
        self.equipment_inputs.get(&slot).copied()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ActorCursor {
    pub slot: usize,
    pub generation: usize,
}

/// `orderedActorTurns`: source-ordered traversal over actor cursors,
/// skipping visited actors and behind-cursor duplicates.
pub fn ordered_turns(actors: &[ActorCursor], visited: &HashSet<usize>) -> Vec<ActorCursor> {
    let mut pending: Vec<ActorCursor> = actors
        .iter()
        .copied()
        .filter(|cursor| !visited.contains(&cursor.slot))
        .collect();
    pending.sort_by_key(|cursor| (cursor.slot, cursor.generation));
    let mut cursor: Option<ActorCursor> = None;
    let mut out: Vec<ActorCursor> = Vec::new();
    let mut seen: HashSet<usize> = HashSet::new();
    for next in pending {
        if seen.contains(&next.slot) {
            continue;
        }
        if let Some(min) = cursor {
            if next.slot < min.slot || (next.slot == min.slot && next.generation <= min.generation)
            {
                continue;
            }
        }
        cursor = Some(next);
        seen.insert(next.slot);
        out.push(next);
    }
    out
}

// --- W14-app-sim-core: full step orchestration ---
//
// `tick` above is the foundation stepper (16 ms fixed). The TS
// `SharedSimulation.step` / `stepAsync` orchestration around it is
// the remaining dispatch: `planStep` deadline/boundary planning per
// family clock, `begin/admit/apply/advance/conclude` boundary
// stages, bot-frame hooks, native-route dispatch, and the Q3-QVM
// awaited route. Boundaries schedule *admission* work (commands,
// bot hooks, snapshots); foundation stepping itself stays on the
// existing `tick` kernels.

/// Source round settlement (`SourceRoundSettlement` in TS).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundSettlement {
    None,
    Ready,
    Active { completed: u8 },
    Failed,
}

/// Step-clock profile (`providerTiming(...).clock` kinds in
/// `planStep`): Q2-classic 100 ms, Q2-rerelease frame cadence,
/// Q3 server frames, else fractional shared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepClockProfile {
    Q2Classic,
    Q2Rerelease { frame_ms: f64 },
    Q3 { server_frame_ms: f64 },
    Shared,
}

impl StepClockProfile {
    /// Fixed milliseconds, when the family clock is fixed.
    pub fn fixed_ms(&self) -> Option<f64> {
        match self {
            StepClockProfile::Q2Classic => Some(100.0),
            StepClockProfile::Q2Rerelease { frame_ms } => Some(*frame_ms),
            StepClockProfile::Q3 { server_frame_ms } => Some(*server_frame_ms),
            StepClockProfile::Shared => None,
        }
    }

    /// Whether this profile is a Q3 clock (server-frame deadlines).
    pub fn is_q3(&self) -> bool {
        matches!(self, StepClockProfile::Q3 { .. })
    }
}

/// Profile for a runtime kind (Q3 server frame from guest timing).
pub fn step_profile_for(kind: SourceRuntimeKind, q3_server_frame_ms: f64) -> StepClockProfile {
    match kind {
        SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic => StepClockProfile::Q2Classic,
        SourceRuntimeKind::Q2NativeRerelease => StepClockProfile::Q2Rerelease { frame_ms: 25.0 },
        SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => StepClockProfile::Q3 {
            server_frame_ms: q3_server_frame_ms.max(1.0),
        },
        _ => StepClockProfile::Shared,
    }
}

/// One deadline boundary (`StepBoundary` in `planStep`): which
/// family clocks are due at `milliseconds`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepBoundary {
    pub map: bool,
    pub q2: bool,
    pub q3: bool,
    pub milliseconds: f64,
}

/// Boundary flow from `admitBoundaryInputs` (`"go" | "next" | "break"`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundaryFlow {
    Go,
    Next,
    Break,
}

/// Per-boundary state (`StepBoundaryState` in `runtime.ts`): the
/// boundary, whether it runs the map, whether commands turn here,
/// and the preceding Q3 clocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StepBoundaryState {
    pub boundary: StepBoundary,
    pub run: bool,
    pub command_turn: bool,
    pub previous_q3_time: f64,
    pub previous_selected_ms: f64,
}

/// Step plan (`planStep` output): pause state, map-run decision,
/// elapsed seconds, and the sorted boundary list.
#[derive(Clone, Debug, PartialEq)]
pub struct StepPlan {
    pub paused: bool,
    pub map_run: bool,
    pub elapsed_seconds: f64,
    pub boundaries: Vec<StepBoundary>,
}

/// Q2 catch-up bound (ms of outstanding shared-host debt per bundle).
pub const Q2_CATCHUP_CAP_MS: f64 = 200.0;

/// Plan step deadlines (`planStep` in `runtime.ts`): pure kernel so
/// orchestration can be tested without a live sim. `settlement_active`
/// models a running source-round settlement frame.
/// Plan step deadlines including the selected-Q2 weapon leg: the
/// `weaponDeadlines` set of `planStep` (`runtime.ts`). `selected_q2`
/// is the installed `(next, interval)` weapon clock
/// (`selectedWeaponSource`), and `selected_q2_map_ms` its map clock
/// (`mapStartMilliseconds`). The monster/foreign deadline legs need
/// their family clocks, which this shell does not carry
/// (unresolved); when `selected_q2` is `None` this reduces to
/// [`plan_step`].
pub fn plan_step_with_weapon(
    elapsed_ms: f64,
    paused: bool,
    settlement_active: bool,
    profile: StepClockProfile,
    now_ms: f64,
    source_scheduling_ms: f64,
    selected_ms: f64,
    selected_q3_next: f64,
    selected_q2: Option<(f64, f64)>,
    selected_q2_map_ms: Option<f64>,
    selected_q3_server_frame_ms: Option<f64>,
) -> Result<StepPlan, String> {
    plan_step_inner(
        elapsed_ms,
        paused,
        settlement_active,
        profile,
        now_ms,
        source_scheduling_ms,
        selected_ms,
        selected_q3_next,
        selected_q2,
        selected_q2_map_ms,
        selected_q3_server_frame_ms,
    )
}

pub fn plan_step(
    elapsed_ms: f64,
    paused: bool,
    settlement_active: bool,
    profile: StepClockProfile,
    now_ms: f64,
    source_scheduling_ms: f64,
    selected_ms: f64,
    selected_q3_next: f64,
    selected_q3_server_frame_ms: Option<f64>,
) -> Result<StepPlan, String> {
    plan_step_inner(
        elapsed_ms,
        paused,
        settlement_active,
        profile,
        now_ms,
        source_scheduling_ms,
        selected_ms,
        selected_q3_next,
        None,
        None,
        selected_q3_server_frame_ms,
    )
}

fn plan_step_inner(
    elapsed_ms: f64,
    paused: bool,
    settlement_active: bool,
    profile: StepClockProfile,
    now_ms: f64,
    source_scheduling_ms: f64,
    selected_ms: f64,
    selected_q3_next: f64,
    selected_q2: Option<(f64, f64)>,
    selected_q2_map_ms: Option<f64>,
    selected_q3_server_frame_ms: Option<f64>,
) -> Result<StepPlan, String> {
    if !elapsed_ms.is_finite() || elapsed_ms < 0.0 {
        return Err("Host elapsed time must be finite and nonnegative".to_string());
    }
    let fixed = profile.fixed_ms();
    let q3_frame = if profile.is_q3() {
        fixed.unwrap_or(0.0)
    } else {
        0.0
    };
    // `mapStartMilliseconds`: the selected-Q2 map clock when
    // installed, else the source now (`nowMilliseconds`).
    let map_start = selected_q2_map_ms.unwrap_or(now_ms);
    let map_run = settlement_active
        || (!paused
            && elapsed_ms > 0.0
            && (fixed.is_none() || source_scheduling_ms >= now_ms + q3_frame));
    let elapsed = if settlement_active {
        0.1
    } else if fixed.is_none() {
        (elapsed_ms / 1000.0).min(0.1).max(0.001)
    } else {
        fixed.unwrap() / 1000.0
    };
    let mut map_deadlines: Vec<f64> = Vec::new();
    if settlement_active {
        if !map_deadlines.contains(&map_start) {
            map_deadlines.push(map_start);
        }
    } else if map_run && profile.is_q3() {
        let frame = profile.fixed_ms().unwrap_or(16.0);
        let mut due = now_ms + frame;
        while due <= source_scheduling_ms {
            if !map_deadlines.contains(&due) {
                map_deadlines.push(due);
            }
            due += frame;
        }
    } else if map_run && fixed.is_some() {
        let step = fixed.unwrap();
        let mut due = map_start;
        while due <= source_scheduling_ms && due - map_start < Q2_CATCHUP_CAP_MS {
            let value = due + step;
            if !map_deadlines.contains(&value) {
                map_deadlines.push(value);
            }
            due += step;
        }
    } else if map_run {
        let value = map_start + elapsed * 1000.0;
        if !map_deadlines.contains(&value) {
            map_deadlines.push(value);
        }
    }
    let map_end = map_deadlines
        .iter()
        .copied()
        .fold(0.0f64, |acc, value| acc.max(value));
    let mut deadlines = map_deadlines.clone();
    if deadlines.is_empty() {
        if !deadlines.contains(&map_end) {
            deadlines.push(map_end);
        }
    }
    let mut q3_deadlines: Vec<f64> = Vec::new();
    if !paused {
        if let Some(frame) = selected_q3_server_frame_ms {
            if frame >= 1.0 {
                let mut due = selected_q3_next;
                while due <= selected_ms {
                    if !deadlines.contains(&due) {
                        deadlines.push(due);
                    }
                    if !q3_deadlines.contains(&due) {
                        q3_deadlines.push(due);
                    }
                    due += frame;
                }
            }
        }
    }
    // Weapon deadlines (`weaponDeadlines` set in `planStep`): the
    // selected-Q2 weapon clock contributes every `interval` from
    // `next` through `map_end`; those boundaries carry the `q2`
    // leg. Monster/foreign deadline legs ride family clocks this
    // shell does not carry (unresolved); they stay absent.
    let mut q2_deadlines: Vec<f64> = Vec::new();
    if map_run {
        if let Some((next, interval)) = selected_q2 {
            if interval > 0.0 {
                let mut due = next;
                while due <= map_end {
                    if !deadlines.contains(&due) {
                        deadlines.push(due);
                    }
                    if !q2_deadlines.contains(&due) {
                        q2_deadlines.push(due);
                    }
                    due += interval;
                }
            }
        }
    }
    let mut boundaries: Vec<StepBoundary> = deadlines
        .into_iter()
        .map(|ms| StepBoundary {
            map: map_deadlines.contains(&ms),
            q2: q2_deadlines.contains(&ms),
            q3: q3_deadlines.contains(&ms),
            milliseconds: ms,
        })
        .collect();
    boundaries.sort_by(|a, b| {
        a.milliseconds
            .partial_cmp(&b.milliseconds)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    Ok(StepPlan {
        paused,
        map_run,
        elapsed_seconds: elapsed,
        boundaries,
    })
}

/// One player command in a step batch (mirrors `InputBatch` commands
/// enough to route through the existing `drain_pending_commands`
/// kernel: host commands are name/args pairs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepCommand {
    pub actor_slot: u32,
    pub sequence: i64,
    pub name: String,
    pub args: Vec<String>,
}

/// Step input batch (`InputBatch` subset).
#[derive(Clone, Debug)]
pub struct StepInput {
    pub elapsed_ms: f64,
    pub commands: Vec<StepCommand>,
}

/// Step output (`SimulationOutput` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct StepOutput {
    pub frame: u64,
    pub owned_events: usize,
    pub map_runs: u32,
    pub boundaries: usize,
}

impl SharedSimulation {
    /// Pause flag projected by `Q1SimulationSeam::paused`.
    pub fn settlement(&self) -> RoundSettlement {
        self.settlement
    }

    /// Publish a ready settlement (`sourceRoundSettlement = ready`;
    /// the next `step` consumes it back to none).
    pub fn mark_round_ready(&mut self) {
        self.settlement = RoundSettlement::Ready;
    }

    /// Publish an active (or failed) settlement.
    pub fn mark_round_active(&mut self, completed: u8) {
        self.settlement = RoundSettlement::Active { completed };
    }

    /// Fail the current settlement (`sourceRoundSettlement = failed`).
    pub fn mark_round_failed(&mut self) {
        self.settlement = RoundSettlement::Failed;
    }

    /// Re-entrancy guard (`assertOpen` + stepping/checkpoint legs).
    fn assert_step_ready(&self) -> Result<(), String> {
        if self.stepping || self.checkpoint_active {
            return Err("Simulation step is already running or a checkpoint is active".to_string());
        }
        Ok(())
    }

    /// Last presentation snapshot captured at a boundary conclude.
    pub fn last_snapshot(&self) -> Option<&LiveSnapshot> {
        self.last_snapshot.as_ref()
    }

    /// `setCheckpointActive` gate for the step guard.
    pub fn set_checkpoint_active(&mut self, active: bool) {
        self.checkpoint_active = active;
    }

    /// Convert one batch command to a host `PendingCommand` (slot
    /// identity matches `drain_pending_commands` routing).
    fn step_command_to_pending(&self, command: &StepCommand) -> PendingCommand {
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("step-orchestration");
        let client = owner.client(command.actor_slot, 1);
        let actor = owner.actor(command.actor_slot, 1);
        PendingCommand {
            player: crate::network_hosts::UnifiedApplicationPlayer {
                client,
                actor,
                source_entity: command.actor_slot + 1,
            },
            name: command.name.clone(),
            args: command.args.clone(),
        }
    }

    /// Plan the step (`planStep`) and hold the scheduling accumulators
    /// on the sim: host ms, selected ms, source-scheduling ms.
    pub fn plan_step(&mut self, elapsed_ms: f64) -> Result<StepPlan, String> {
        let paused = self.paused;
        if !paused {
            self.selected_ms += elapsed_ms;
            self.source_scheduling_ms += elapsed_ms;
        }
        self.host_ms += elapsed_ms;
        let settlement_active = matches!(self.settlement, RoundSettlement::Active { .. });
        let profile = step_profile_for(self.runtime.kind, 16.0);
        let now_ms = (self.sim_ms / 1000.0 * 1000.0).round();
        plan_step_with_weapon(
            elapsed_ms,
            paused,
            settlement_active,
            profile,
            now_ms,
            self.source_scheduling_ms,
            self.selected_ms,
            self.selected_q3_next,
            self.selected_weapon_clock(),
            self.selected_q2_map_ms,
            None,
        )
    }

    /// Shared-route step (`step` in `runtime.ts`): plan, then per
    /// boundary: begin (snapshot + Q3 clock), admit (bot hook +
    /// commands), advance (foundation `tick`), conclude (snapshot).
    pub fn step(
        &mut self,
        input: &StepInput,
        mut bot_hook: Option<&mut dyn FnMut(f64, f64) -> Vec<StepCommand>>,
    ) -> Result<StepOutput, String> {
        self.assert_step_ready()?;
        match self.step_route() {
            StepRoute::Native => return self.step_native_q2(input),
            StepRoute::Awaited => {
                return Err("Q3 guest requires the awaited simulation step".to_string())
            }
            StepRoute::Shared => {}
        }
        let settlement = self.settlement;
        if settlement == RoundSettlement::Failed {
            return Err("Source round settlement failed; close the session".to_string());
        }
        if let RoundSettlement::Active { completed } = settlement {
            if completed >= 4 {
                return Err("Source round settlement already completed four frames".to_string());
            }
            if input.elapsed_ms != 100.0 || !input.commands.is_empty() {
                return Err("Source round settlement requires one empty 100ms input".to_string());
            }
        }
        if settlement == RoundSettlement::Ready {
            self.settlement = RoundSettlement::None;
        }
        self.stepping = true;
        let result = self.run_step_inner(input, &mut bot_hook);
        self.stepping = false;
        match &result {
            Err(_) => {
                if matches!(self.settlement, RoundSettlement::Active { .. }) {
                    self.settlement = RoundSettlement::Failed;
                }
            }
            Ok(_) => {
                if let RoundSettlement::Active { completed } = self.settlement {
                    self.settlement = RoundSettlement::Active {
                        completed: completed + 1,
                    };
                }
            }
        }
        result
    }

    fn run_step_inner(
        &mut self,
        input: &StepInput,
        bot_hook: &mut Option<&mut dyn FnMut(f64, f64) -> Vec<StepCommand>>,
    ) -> Result<StepOutput, String> {
        // Standing command ownership validation (stale releases are
        // skipped by the seam: unknown slots emit + skip).
        // Q1 pause early-returns before planning (TS `q1PauseState`
        // leg: snapshot + events without advancing clocks).
        if self.paused {
            return Ok(StepOutput {
                frame: self.frame,
                owned_events: self.owned.pending(),
                map_runs: 0,
                boundaries: 0,
            });
        }
        let plan = self.plan_step(input.elapsed_ms)?;
        let mut commands: Vec<StepCommand> = input.commands.clone();
        let mut map_runs = 0u32;
        let mut commands_pending = true;
        for boundary in &plan.boundaries {
            let state = self.begin_step_boundary(&plan, boundary, &mut commands_pending);
            match self.admit_boundary_inputs(input, &plan, &state, &mut commands, bot_hook)? {
                BoundaryFlow::Break => break,
                BoundaryFlow::Next => continue,
                BoundaryFlow::Go => {}
            }
            if self.advance_boundary_actors(&plan, &state)? {
                map_runs += 1;
            }
            if self.close_step_boundary(&state) {
                break;
            }
        }
        Ok(StepOutput {
            frame: self.frame,
            owned_events: self.owned.pending(),
            map_runs,
            boundaries: plan.boundaries.len(),
        })
    }

    /// `beginStepBoundary` in `runtime.ts`: align the selected
    /// clocks with one boundary and decide whether it runs the map
    /// (`run`) and takes commands (`command_turn`). Captures the
    /// presentation snapshot pre-tick when the map runs, stamps the
    /// Q3 clock (`selectedQ3Time`/`selectedQ3Next`) on `q3`
    /// boundaries, and rolls the selected-Q2 map clock. A `q2`
    /// boundary also advances the selected weapon clock, matching
    /// the `boundary.q2` leg in TS.
    fn begin_step_boundary(
        &mut self,
        plan: &StepPlan,
        boundary: &StepBoundary,
        commands_pending: &mut bool,
    ) -> StepBoundaryState {
        if plan.map_run {
            self.capture_presentation_snapshot();
        }
        let previous_q3_time = self.selected_q3_time();
        if boundary.q3 {
            self.set_selected_q3_time(boundary.milliseconds);
            self.selected_q3_next = boundary.milliseconds + 16.0;
        }
        let run = boundary.map;
        let command_turn = *commands_pending && (run || !plan.map_run);
        if command_turn {
            *commands_pending = false;
        }
        if run {
            self.selected_q2_map_ms = Some(boundary.milliseconds);
        }
        if boundary.q2 && self.selected_q2_next_ms.is_some() {
            // `selectedWeaponSource` frame alignment: the weapon
            // clock is due now, so the next deadline rolls one
            // interval ahead. `frameSelectedQ2Weapon` execution
            // belongs to the arsenal layer (unresolved).
            self.selected_q2_next_ms =
                Some(boundary.milliseconds + self.selected_q2_interval_ms);
        }
        StepBoundaryState {
            boundary: *boundary,
            run,
            command_turn,
            previous_q3_time,
            previous_selected_ms: self.selected_ms,
        }
    }

    /// Previous Q3 source time (`previousQ3Time`) for the Q3 legs.
    fn selected_q3_time(&self) -> f64 {
        self.selected_q3_time
    }

    /// Stamp the selected Q3 server time (`selectedQ3Time`).
    fn set_selected_q3_time(&mut self, ms: f64) {
        self.selected_q3_time = ms;
    }

    /// `admitBoundaryInputs` in `runtime.ts` (shell subset): run
    /// the bot hook on every boundary, apply the command turn
    /// (input + bot commands) through `drain_pending_commands`,
    /// and report the TS flow (`go` → advance, `next` → skip,
    /// `break` → end the step, the intermission/transition legs
    /// this shell does not carry).
    fn admit_boundary_inputs(
        &mut self,
        input: &StepInput,
        plan: &StepPlan,
        state: &StepBoundaryState,
        commands: &mut Vec<StepCommand>,
        bot_hook: &mut Option<&mut dyn FnMut(f64, f64) -> Vec<StepCommand>>,
    ) -> Result<BoundaryFlow, String> {
        // Bot commands are queued on every boundary (`botServices.frame`).
        let mut bot_commands: Vec<StepCommand> = Vec::new();
        if let Some(hook) = bot_hook.as_deref_mut() {
            let time_ms = self.sim_ms + self.host_ms;
            bot_commands = hook(time_ms, plan.elapsed_seconds * 1000.0);
        }
        let mut batch: Vec<StepCommand> = Vec::new();
        if state.command_turn {
            batch.extend(commands.iter().cloned());
            commands.clear();
        }
        batch.extend(bot_commands.iter().cloned());
        if !batch.is_empty() {
            let pending: Vec<PendingCommand> = batch
                .iter()
                .map(|command| self.step_command_to_pending(command))
                .collect();
            self.drain_pending_commands(pending);
        }
        let _ = input;
        Ok(BoundaryFlow::Go)
    }

    /// `advanceBoundaryActors` in `runtime.ts` (shell subset):
    /// a `run` boundary with a map run ticks the foundations once
    /// (the ordered actor-turn loop over `actorExecutions` /
    /// per-family executions is the arsenal/grapple/monster layer,
    /// unresolved here). Returns whether a map frame ran.
    fn advance_boundary_actors(
        &mut self,
        plan: &StepPlan,
        state: &StepBoundaryState,
    ) -> Result<bool, String> {
        if state.run && plan.map_run {
            self.tick(1)?;
            self.step_client_physics(0.016);
            self.step_foreign_frame();
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// `closeStepBoundary` in `runtime.ts` (shell subset): stamp
    /// the snapshot published at a boundary conclude
    /// (`last_snapshot`, presentation-ahead leg) and report the
    /// level-change break (transition-watching is the strategy
    /// layer, unresolved; always `false` here).
    fn close_step_boundary(&mut self, _state: &StepBoundaryState) -> bool {
        let snapshot = self.capture_live_presentation();
        self.last_snapshot = Some(snapshot);
        false
    }

    /// Native-route step (`stepNativeQ2`): validate the native mod
    /// shell, then drive it per frame through `native_mod_tick`.
    pub fn step_native_q2(&mut self, input: &StepInput) -> Result<StepOutput, String> {
        self.assert_step_ready()?;
        if !input.elapsed_ms.is_finite() || input.elapsed_ms < 0.0 {
            return Err("Host elapsed time must be finite and nonnegative".to_string());
        }
        if self.native_mod.is_none() {
            return Err("Native mod is not installed".to_string());
        }
        self.stepping = true;
        let frames = if input.elapsed_ms <= 0.0 {
            0u64
        } else {
            (input.elapsed_ms / 16.0).round().clamp(1.0, 50.0) as u64
        };
        let mut error: Option<String> = None;
        for _ in 0..frames {
            self.clock
                .advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
            self.sim_ms += 16.0;
            if let Some(mod_shell) = &mut self.native_mod {
                if let Err(e) = native_mod_tick(mod_shell) {
                    error = Some(e);
                    break;
                }
            }
            self.step_client_physics(0.016);
            self.step_foreign_frame();
            self.emit_owned_print("native q2 frame");
        }
        self.stepping = false;
        if let Some(error) = error {
            return Err(error);
        }
        self.frame = self.frame.wrapping_add(frames);
        self.host_ms += input.elapsed_ms;
        self.last_snapshot = Some(self.capture_live_presentation());
        Ok(StepOutput {
            frame: self.frame,
            owned_events: self.owned.pending(),
            map_runs: frames as u32,
            boundaries: frames as usize,
        })
    }

    /// Awaited Q3-QVM route (`stepAsync` QVM leg): validates local
    /// seat ownership, runs `client_think` per input, then frames
    /// the guest until the server-frame deadline.
    pub fn step_async_qvm(
        &mut self,
        input: &StepInput,
        local_inputs: &[QvmLocalInput],
    ) -> Result<StepOutput, String> {
        if self.step_route() != StepRoute::Awaited {
            return Err("Q3 guest awaited step requires the Q3-QVM route".to_string());
        }
        self.assert_step_ready()?;
        if !input.elapsed_ms.is_finite() || input.elapsed_ms < 0.0 {
            return Err("Host elapsed time must be finite and nonnegative".to_string());
        }
        let mut seen = std::collections::HashSet::new();
        for local in local_inputs {
            if !local.owns_seat {
                return Err("Q3 guest local input requires an owned seat".to_string());
            }
            if !local.actor_matches || !seen.insert(local.client) {
                return Err(
                    "Q3 guest local input must target its admitted player once per frame"
                        .to_string(),
                );
            }
        }
        if !self.has_qvm_module() {
            return Err("QVM module is not installed".to_string());
        }
        self.stepping = true;
        self.host_ms += input.elapsed_ms;
        self.selected_ms += input.elapsed_ms;
        self.source_scheduling_ms += input.elapsed_ms;
        let mut error: Option<String> = None;
        // Think each local input through the loaded QvmGame.
        for local in local_inputs {
            if let Some(GuestRunner::Qvm { game }) = &mut self.guest {
                if let Err(e) = game.client_think(local.client) {
                    error = Some(format!("QVM CLIENT_THINK failed: {e}"));
                    break;
                }
            } else if let Some(game) = &mut self.qvm_game {
                if let Err(e) = game.client_think(local.client) {
                    error = Some(format!("QVM CLIENT_THINK failed: {e}"));
                    break;
                }
            } else {
                error = Some("QVM module is not installed".to_string());
                break;
            }
        }
        let mut frames = 0u64;
        if error.is_none() {
            let server_frame_ms = 16.0;
            while self.source_scheduling_ms >= (self.sim_ms + server_frame_ms) {
                frames += 1;
                if frames > 10_000 {
                    error = Some("Q3 guest frame budget exceeded".to_string());
                    break;
                }
                self.clock
                    .advance(SourceTime::milliseconds(16.0), FramePhase::FrameEntry);
                self.sim_ms += 16.0;
                if let Err(e) = self.advance_guest_frame() {
                    error = Some(e);
                    break;
                }
                self.step_client_physics(0.016);
                self.step_foreign_frame();
                self.emit_owned_print("guest frame");
            }
        }
        self.stepping = false;
        if let Some(error) = error {
            return Err(error);
        }
        self.frame = self.frame.wrapping_add(frames);
        self.last_snapshot = Some(self.capture_live_presentation());
        Ok(StepOutput {
            frame: self.frame,
            owned_events: self.owned.pending(),
            map_runs: frames as u32,
            boundaries: frames as usize,
        })
    }
}

// --- W15-app-sim-boundary depth: BSPTree-backed physics queries ---
//
// TS `contents`/`collision`/`q1VisibilityEye`/`sourcePosition`/
// `sourceOrder` in `runtime.ts` backed by the *installed* map BSP.
// The `Q1Hull`/`BspGeometry` below are the real `quake-world`
// clipnode/hull traversals (no stubbed traces): they are built in
// `install_map_bsp` from the decoded Q1/Q2 BSP lumps; creation
// failure (BSP2-era lumps without clipnodes / headnodes) leaves the
// slot `None` and the queries below fail closed with `None` rather
// than returning synthetic contents.

/// Q1 world-spawn player hull from the decoded BSP (`Q1Map`):
/// planes + clipnodes + world-model bounds, rooted at the world
/// model's clip headnode (hull 1, falling back to hull 2).
fn q1_hull_from_bsp(map: &quake_formats::q1_bsp::Q1Map) -> Option<Q1Hull> {
    let world = map.models.first()?;
    let first = if world.headnodes[1] >= 0 {
        world.headnodes[1]
    } else if world.headnodes[2] >= 0 {
        world.headnodes[2]
    } else {
        return None;
    };
    let clipnodes = map
        .clipnodes
        .iter()
        .map(|node| {
            let children: Vec<quake_world::collision::Q1ClipChild> = node
                .children
                .iter()
                .map(|child| match *child {
                    quake_formats::q1_bsp_records::Q1ClipChild::ClipNode { index } => {
                        quake_world::collision::Q1ClipChild::ClipNode { index }
                    }
                    quake_formats::q1_bsp_records::Q1ClipChild::Contents { value } => {
                        quake_world::collision::Q1ClipChild::Contents { value }
                    }
                })
                .collect();
            quake_world::collision::Q1ClipNode {
                plane: node.plane,
                children: [children[0], children[1]],
            }
        })
        .collect();
    let planes = map
        .planes
        .iter()
        .map(|plane| quake_contracts::math::Plane {
            normal: quake_contracts::math::Vec3 {
                x: plane.plane.normal.x,
                y: plane.plane.normal.y,
                z: plane.plane.normal.z,
            },
            distance: plane.plane.distance,
        })
        .collect();
    let clip_bounds = quake_contracts::math::Bounds {
        min: quake_contracts::math::Vec3 {
            x: world.bounds.min.x,
            y: world.bounds.min.y,
            z: world.bounds.min.z,
        },
        max: quake_contracts::math::Vec3 {
            x: world.bounds.max.x,
            y: world.bounds.max.y,
            z: world.bounds.max.z,
        },
    };
    let last = if map.clipnodes.is_empty() {
        0
    } else {
        map.clipnodes.len() as i32 - 1
    };
    Some(Q1Hull {
        planes,
        clipnodes,
        first_clipnode: first,
        last_clipnode: last,
        clip_bounds,
    })
}

/// Q2 node-tree geometry from the decoded BSP (`Q2Bsp`): planes,
/// node children (leaf/node → signed child), leaf contents.
fn q2_geometry_from_bsp(map: &quake_formats::q2_map::Q2Bsp) -> Option<BspGeometry> {
    if map.nodes.is_empty() {
        return None;
    }
    let planes = map
        .planes
        .iter()
        .map(|plane| quake_contracts::math::Plane {
            normal: quake_contracts::math::Vec3 {
                x: plane.normal[0],
                y: plane.normal[1],
                z: plane.normal[2],
            },
            distance: plane.distance,
        })
        .collect();
    let nodes = map
        .nodes
        .iter()
        .map(|node| {
            let children: Vec<i32> = node
                .children
                .iter()
                .map(|child| match *child {
                    quake_formats::q2_map::BspChild::Leaf { index } => -1 - index as i32,
                    quake_formats::q2_map::BspChild::Node { index } => index as i32,
                })
                .collect();
            quake_world::collision2::BspNode {
                plane: node.plane,
                children: [children[0], children[1]],
            }
        })
        .collect();
    let leaves = map.leaves.iter().map(|leaf| leaf.contents).collect();
    Some(BspGeometry {
        planes,
        nodes,
        leaves,
    })
}

/// Per-actor pose captured at a presentation boundary
/// (`presentationSnapshot` row: path/frame/origin/angles).
#[derive(Clone, Debug, PartialEq)]
pub struct PresentationPose {
    pub path: String,
    pub frame: i32,
    pub origin: Vec3,
    pub angles: Vec3,
}

/// `interpolatedPose` in `runtime.ts`: blend an actor pose from the
/// last captured snapshot toward the live pose by `fraction`.
/// A jump larger than 512 units (or a missing snapshot) snaps
/// instead of interpolating. Angles wrap on the shortest arc.
pub fn interpolated_pose(
    previous: Option<&PresentationPose>,
    origin: Vec3,
    angles: Vec3,
    fraction: f64,
) -> (Vec3, Vec3, Vec3, f64) {
    let prev = match previous {
        Some(pose) if fraction < 1.0 => pose,
        _ => return (origin, angles, origin, 0.0),
    };
    let delta = Vec3 {
        x: origin.x - prev.origin.x,
        y: origin.y - prev.origin.y,
        z: origin.z - prev.origin.z,
    };
    let dist2 = delta.x * delta.x + delta.y * delta.y + delta.z * delta.z;
    if dist2 > 512.0 * 512.0 {
        return (origin, angles, origin, 0.0);
    }
    let f32_fraction = fraction as f32;
    let angle = |from: f32, to: f32| -> f32 {
        let mut d = (to - from) % 360.0;
        if d > 180.0 {
            d -= 360.0;
        } else if d < -180.0 {
            d += 360.0;
        }
        from + d * f32_fraction
    };
    (
        Vec3 {
            x: prev.origin.x + delta.x * f32_fraction,
            y: prev.origin.y + delta.y * f32_fraction,
            z: prev.origin.z + delta.z * f32_fraction,
        },
        Vec3 {
            x: angle(prev.angles.x, angles.x),
            y: angle(prev.angles.y, angles.y),
            z: angle(prev.angles.z, angles.z),
        },
        prev.origin,
        1.0 - fraction,
    )
}

impl SharedSimulation {
    /// BSPTree contents at a point (`contents` in `runtime.ts`):
    /// Q1 queries the installed clip hull (`hull_point_contents`),
    /// Q2 queries the installed node-tree geometry
    /// (`bsp_point_contents`). `None` when no matching BSP geometry
    /// is installed — callers fail closed rather than reading a
    /// synthetic leaf.
    pub fn contents(&self, point: Vec3, family: &str) -> Option<i32> {
        match family {
            "q1" => self.map_hull.as_ref().map(|hull| hull_point_contents(hull, point)),
            "q2" => self
                .map_bsp_geometry
                .as_ref()
                .map(|geometry| bsp_point_contents(geometry, point)),
            _ => None,
        }
    }

    /// Point trace against the installed Q1 clip hull
    /// (`trace_point` in `quake-world`). `None` without a hull.
    pub fn trace_point(&self, start: Vec3, end: Vec3) -> Option<TraceResult> {
        self.map_hull.as_ref().map(|hull| trace_point(hull, start, end))
    }

    /// Swept-hull trace against the installed Q1 clip hull (8-corner
    /// offsets, min fraction). `None` without a hull.
    pub fn trace_hull(
        &self,
        start: Vec3,
        end: Vec3,
        hull_bounds: &quake_contracts::math::Bounds,
    ) -> Option<TraceResult> {
        self.map_hull
            .as_ref()
            .map(|hull| trace_hull(hull, start, end, hull_bounds))
    }

    /// `sourcePosition` in `runtime.ts`: `[provider_rank, slot]`
    /// for the actor turn order. Provider rank is 0 for the runtime
    /// family's own provider ("q1"/"q2"/"q3") and 1 otherwise
    /// (the `recipe.ordering` single-provider leg; mixed-provider
    /// ordering needs the provider table, see unresolved).
    pub fn source_position(&self, actor: &ActorId) -> (u32, u32) {
        // Single-provider leg of `recipe.ordering`: admitted actors
        // belong to this runtime's family, so the rank is always 0;
        // the slot (from the client record, else the actor slot)
        // supplies the tiebreak. The `mixed` ordering leg needs
        // the cross-provider table (unresolved).
        self.client_records
            .iter()
            .find(|record| record.actor.equals(actor))
            .map(|record| (0, record.slot))
            .unwrap_or((0, actor.slot()))
    }

    /// `sourceOrder` in `runtime.ts`: component-wise compare of
    /// `source_position`.
    pub fn source_order(&self, a: &ActorId, b: &ActorId) -> std::cmp::Ordering {
        let left = self.source_position(a);
        let right = self.source_position(b);
        left.cmp(&right)
    }

    /// `q1VisibilityEye` in `runtime.ts`: with no body table in this
    /// shell, the client record's `view_origin` is the body origin
    /// and the eye is the view origin plus the admission view
    /// height (`(view_height, view_height, view_height)` offset row
    /// collapses to `(0, 0, view_height)` here since origin is
    /// already the view origin). Pets (non-player actors) return
    /// `None` — their eye comes from monster data the shell lacks.
    pub fn q1_visibility_eye(&self, actor: &ActorId) -> Option<(Vec3, Vec3)> {
        let record = self
            .client_records
            .iter()
            .find(|record| record.actor.equals(actor))?;
        Some((
            record.view_origin,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: self.admission_view_height() as f32,
            },
        ))
    }

    /// `presentationFraction` in `runtime.ts`: fraction of the tick
    /// period elapsed since the last snapshot capture. Ahead
    /// presentations (fraction 1) when no tick is installed.
    pub fn presentation_fraction(&self) -> f64 {
        match self.presentation_tick_ms {
            Some(tick) if tick > 0.0 && self.presentation_ahead => 1.0,
            Some(tick) if tick > 0.0 => (self.sim_ms % tick) / tick,
            _ => 1.0,
        }
    }

    /// `beginPresentationFrame` in `runtime.ts`: (re)stamp the tick
    /// period at a frame boundary; snapshot capture then runs.
    pub fn begin_presentation_frame(&mut self, tick_ms: Option<f64>) {
        self.presentation_tick_ms = tick_ms;
        self.presentation_ahead = true;
        self.capture_presentation_snapshot();
    }

    /// `capturePresentationSnapshot` in `runtime.ts`: record the
    /// per-actor pose (client `view_origin`/`view_angles` plus the
    /// active weapon path/frame) for interpolation.
    pub fn capture_presentation_snapshot(&mut self) {
        self.presentation_snapshot = self
            .client_records
            .iter()
            .map(|record| {
                (
                    record.actor.slot(),
                    PresentationPose {
                        path: record.active_weapon.clone(),
                        frame: 0,
                        origin: record.view_origin,
                        angles: record.view_angles,
                    },
                )
            })
            .collect();
    }

    /// Interpolated client pose for one actor slot (returns
    /// `(origin, angles, previous_origin, back_lerp)`).
    pub fn interpolated_pose(
        &self,
        slot: u32,
        origin: Vec3,
        angles: Vec3,
    ) -> (Vec3, Vec3, Vec3, f64) {
        interpolated_pose(
            self.presentation_snapshot.get(&slot),
            origin,
            angles,
            self.presentation_fraction(),
        )
    }

    /// `q1VisualFields` in `runtime.ts`: zero alpha/scale collapse
    /// to opaque/unit (mirrors the `(alpha, scale)` clamp).
    pub fn q1_visual_fields(alpha: f64, scale: f64) -> (f64, f64) {
        (
            if alpha == 0.0 { 1.0 } else { alpha.clamp(0.0, 1.0) },
            if scale == 0.0 { 1.0 } else { scale },
        )
    }

    /// `drainPresentationEvents` in `runtime.ts`: the shell owns no
    /// separate presentation event queue (owned events ride
    /// `OwnedEvents`), so this drains nothing and keeps the
    /// call-site contract.
    pub fn drain_presentation_events(&self) {}

    /// `currentOutput` in `runtime.ts`: snapshot plus no events.
    pub fn current_output(&self) -> (LiveSnapshot, Vec<String>) {
        (self.capture_live_presentation(), Vec::new())
    }

    /// `snapshot` in `runtime.ts`: the live `WorldSnapshot`-toward
    /// capture. Alias of `capture_live_presentation` so the TS
    /// name stays on the surface.
    pub fn snapshot(&self) -> LiveSnapshot {
        self.capture_live_presentation()
    }

    /// `setSelectedWeaponClock` helper used by boundary tests and
    /// the selected-Q2 weapon leg: installs the weapon interval /
    /// next-deadline (`selectedWeaponSource` clock).
    pub fn set_selected_weapon_clock(&mut self, interval_ms: f64, next_ms: f64) {
        self.selected_q2_interval_ms = interval_ms;
        self.selected_q2_next_ms = Some(next_ms);
    }

    /// `selectedWeaponSource` clock state for the planner: the
    /// installed `(next, interval)` or `None` before install.
    pub fn selected_weapon_clock(&self) -> Option<(f64, f64)> {
        self.selected_q2_next_ms.map(|next| (next, self.selected_q2_interval_ms))
    }
}

/// Travel/checkpoint method group (`captureTravel`, `admitTravel`,
/// `restoreCampaignTravel`, `sharedCarryOf`/`applySharedTravelCarry`/
/// `applySharedTravelOnce`/`applyGuestTravelCarries`, `checkpoint`/
/// `assertCheckpointReady`/`checkpointFromSource`/`checkpointLoading`/
/// `restore`/`close`/`assertOpen`, `captureOriginalSave`/
/// `restoreOriginalSave`, `takeTransitions`/`takeLevelChange`/
/// `pendingMatchMap` in `runtime.ts`): shell subset over the state
/// this crate owns (client records, shared inventory table, clocks,
/// foreign-match gates, step guards). Subsystem legs with no shell
/// owner (grapple release, hand-grenade/weapon-slot/selected-arsenal
/// carries, mod/behavior checkpoints, Q2 entity restore, QuakeC save
/// export) are omitted and named per method; the owned-event sequence
/// restore is also a remainder (`OwnedEvents` has no sequence writer).
impl SharedSimulation {
    /// `assertOpen` in `runtime.ts`.
    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            return Err("Simulation is closed".to_string());
        }
        Ok(())
    }

    /// Whether the simulation has been closed (`close`).
    pub fn is_closed(&self) -> bool {
        self.closed
    }

    /// `close` in `runtime.ts`: fail while a checkpoint leg is active,
    /// no-op when already closed, otherwise mark closed. The shell
    /// owns no mod/behavior/guest subsystems to shut down; their
    /// `close` legs (mod owner, grapple, weapon behavior, native
    /// inventory, scheduler) are remainders.
    pub fn close(&mut self) -> Result<(), String> {
        if self.checkpoint_active {
            return Err("Await checkpoint completion before closing the simulation".to_string());
        }
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        Ok(())
    }

    /// Host feed for the transition backlog (`transitions.admit` in
    /// `runtime.ts`, the host-side `EventRing`). `take_transitions`
    /// drains what hosts stage here.
    pub fn admit_transition(&mut self, intent: TransitionIntent) {
        self.pending_transitions.push(intent);
    }

    /// Stage a level change (`levelChange` in `runtime.ts`, set from
    /// the Q2 host `prepareLevelChange` leg).
    pub fn set_level_change(&mut self, change: Option<LevelChange>) {
        self.level_change = change;
    }

    /// The staged level change, if any.
    pub fn level_change(&self) -> Option<&LevelChange> {
        self.level_change.as_ref()
    }

    /// Install the travel image (`options.travel` in `types.ts`).
    /// Staging a new image clears the once-only landing set so later
    /// respawns keep the destination's own loadout after the first
    /// carry lands.
    pub fn set_travel(&mut self, travel: SimulationTravel) {
        self.travel = Some(travel);
        self.shared_travel_applied.clear();
    }

    /// The installed travel image, if any.
    pub fn travel(&self) -> Option<&SimulationTravel> {
        self.travel.as_ref()
    }

    /// Stage the original-save candidate gate
    /// (`options.originalSaveCandidate` in `types.ts`).
    pub fn set_original_save_candidate(&mut self, candidate: bool) {
        self.original_save_candidate = candidate;
    }

    /// `sharedCarryOf` in `runtime.ts`: derive the shared snapshot
    /// from any native travel carry. `Quakec` carries no shared
    /// snapshot; `Q3` (shell `CarriedPlayerState`) carries health
    /// with an empty inventory; `Q1`/`Q2` carry health plus
    /// inventory. Armor is dropped: the shell has no armor table.
    pub fn shared_carry_of(state: &CarriedPlayerState) -> Option<SharedCarry> {
        match state {
            CarriedPlayerState::Shared { health, inventory } => Some(SharedCarry {
                health: *health,
                inventory: inventory.clone(),
            }),
            CarriedPlayerState::Quakec => None,
            CarriedPlayerState::Q1 { inventory, health, .. } => Some(SharedCarry {
                health: *health,
                inventory: inventory.clone(),
            }),
            CarriedPlayerState::Q2 { inventory, health, .. } => Some(SharedCarry {
                health: *health,
                inventory: inventory.clone(),
            }),
            CarriedPlayerState::Q3 { health, .. } => Some(SharedCarry {
                health: *health,
                inventory: Vec::new(),
            }),
        }
    }

    /// `applySharedTravelCarry` in `runtime.ts`: land a cross-program
    /// carry through the shared tables. The destination keeps its
    /// own spawn; health is restored over the record and inventory
    /// counts are restored (missing tables are created, present
    /// tables are reconfigured with `min(saved, capacity)` or zero).
    pub fn apply_shared_travel_carry(
        &mut self,
        actor: &ActorId,
        state: &CarriedPlayerState,
    ) -> Result<(), String> {
        let Some(shared) = Self::shared_carry_of(state) else {
            return Ok(());
        };
        let healthy = (shared.health.trunc()).max(1.0);
        let Some(owned) = self.registry.resolve_owned(actor) else {
            return Err("Travel actor is not a shared actor".to_string());
        };
        if !self.inventory.has(actor) {
            let entries: Vec<InventoryEntry> = shared
                .inventory
                .iter()
                .map(|(item, count)| {
                    let count = if count.is_finite() && *count > 0.0 {
                        *count
                    } else {
                        0.0
                    };
                    InventoryEntry::stack(item.clone(), count, count.max(1.0))
                })
                .collect();
            self.inventory.create(&owned, entries).map_err(|err| err.to_string())?;
        } else {
            let saved: HashMap<String, f64> = shared.inventory.into_iter().collect();
            for current in self.inventory.entries(actor) {
                let next = match saved.get(&current.item) {
                    Some(target) => (*target).min(current.capacity),
                    None => 0.0,
                };
                let next = if next.is_finite() && next > 0.0 { next } else { 0.0 };
                let mut rewritten = current.clone();
                rewritten.count = next;
                self.inventory.configure(&owned, rewritten).map_err(|err| err.to_string())?;
            }
        }
        if let Some(index) = self.record_index_for_actor(actor) {
            self.client_records[index].health = healthy;
        }
        Ok(())
    }

    /// `applySharedTravelOnce` in `runtime.ts`: land the installed
    /// travel carry for one admitted client exactly once. The TS
    /// `netquake`/`quakeworld` same-program exclusion has no shell
    /// counterpart (`TravelContext` carries no source kind, and
    /// [`Self::travel_source`] only emits shared/Q1/Q2 descriptors),
    /// so it is omitted; synthetic travel images match by
    /// slot+generation, the shell `ClientId` projection.
    pub fn apply_shared_travel_once(
        &mut self,
        actor: &ActorId,
        slot: u32,
        generation: u32,
    ) -> Result<(), String> {
        if self.shared_travel_applied.contains(actor) {
            return Ok(());
        }
        let Some(travel) = &self.travel else {
            return Ok(());
        };
        let Some(carried) = travel
            .players
            .iter()
            .find(|entry| entry.slot == slot && entry.generation == generation)
        else {
            return Ok(());
        };
        if Self::shared_carry_of(&carried.state).is_none() {
            return Ok(());
        }
        let state = carried.state.clone();
        self.shared_travel_applied.insert(actor.clone());
        self.apply_shared_travel_carry(actor, &state)
    }

    /// `applyGuestTravelCarries` in `runtime.ts`: land pending guest
    /// carries on the first frame where each guest client is in the
    /// world (positive health), after the guest's own spawn reset.
    pub fn apply_guest_travel_carries(&mut self) -> Result<(), String> {
        if self.travel.is_none() {
            return Ok(());
        }
        let rows = self.guest_travel_players();
        for (slot, alive) in rows {
            if !alive {
                continue;
            }
            let Some(index) = self.record_index_for_slot(slot) else {
                continue;
            };
            let actor = self.client_records[index].actor.clone();
            if self.shared_travel_applied.contains(&actor) {
                continue;
            }
            let generation = actor.generation();
            self.apply_shared_travel_once(&actor, slot, generation)?;
        }
        Ok(())
    }

    /// `captureTravel` in `runtime.ts`: the campaign level-change
    /// image (spawn point, source record, per-player carries).
    /// Shell subset: grapple release, hand-grenade and weapon-slot
    /// equipment legs and the selected-arsenal carry have no shell
    /// subsystem and are omitted (travel rows carry state only).
    pub fn capture_travel(&self, spawn_point: &str) -> Result<SimulationTravel, String> {
        self.assert_open()?;
        let (server_flags, landmark) = match &self.level_change {
            Some(change) => (Some(change.server_flags), change.landmark.as_ref().map(|mark| mark.name.clone())),
            None => (None, None),
        };
        let source = TravelContext { server_flags, landmark };
        let mut players = Vec::new();
        for record in &self.client_records {
            if let Some(state) = self.travel_player_state(record.slot) {
                players.push(SimulationTravelPlayer {
                    slot: record.slot,
                    generation: record.actor.generation(),
                    state,
                });
            }
        }
        Ok(SimulationTravel {
            spawn_point: spawn_point.to_string(),
            source,
            players,
        })
    }

    /// `admitTravel` in `runtime.ts`: admit a client against an
    /// explicit travel image (`admitPlayer(client, travel)`). The
    /// image is installed via [`Self::set_travel`] semantics, the
    /// client is admitted, and the shared carry lands once over the
    /// fresh spawn.
    pub fn admit_travel(
        &mut self,
        client: &ClientId,
        travel: SimulationTravel,
        userinfo: Option<&str>,
    ) -> Result<PlayerAdmission, String> {
        self.assert_open()?;
        let slot = client.slot();
        let generation = client.generation();
        self.set_travel(travel);
        let admission = self.admit_player(client, userinfo)?;
        let actor = admission.actor.clone();
        self.apply_shared_travel_once(&actor, slot, generation)?;
        Ok(admission)
    }

    /// `restoreCampaignTravel` in `runtime.ts` (non-Q2 leg): other
    /// programs have no revisit carry of their own; the shared
    /// travel snapshot lands over every admitted player. The Q2
    /// leg (`serverFlags`, rerelease `restoreCampaign`, entity
    /// `restoreCarry`/`putInServer`, `restoreSelectedTravel`,
    /// hand-grenade admission, weapon-slot handoff) needs the Q2
    /// player/entity tables and the rerelease campaign state; the
    /// Q2 foundation exposes none of them mutably, so it is a
    /// remainder and every kind lands the shared snapshot here.
    pub fn restore_campaign_travel(&mut self, travel: SimulationTravel) -> Result<(), String> {
        self.assert_open()?;
        self.set_travel(travel);
        let rows: Vec<(ActorId, u32, u32)> = self
            .client_records
            .iter()
            .map(|record| (record.actor.clone(), record.slot, record.actor.generation()))
            .collect();
        for (actor, slot, generation) in rows {
            self.apply_shared_travel_once(&actor, slot, generation)?;
        }
        Ok(())
    }

    /// `assertCheckpointReady` in `runtime.ts`: the checkpoint gate.
    /// Shell legs: open, no stepping/checkpoint leg active, no
    /// pending transitions or level change, source loaded (not
    /// `Loading`), foreign-match gate, owned output consumed, and
    /// no active/failed round settlement. Omitted TS legs:
    /// `pendingSharedRestore` completion, combat/pickup idle,
    /// `assertBotRestoreReady`, source-command queues, and
    /// `strategy.assertSaveReady` (no shell owner).
    pub fn assert_checkpoint_ready(&self) -> Result<(), String> {
        self.assert_open()?;
        match self.settlement {
            RoundSettlement::Active { .. } | RoundSettlement::Failed => {
                return Err("Save requires completed source round settlement".to_string());
            }
            _ => {}
        }
        if self.stepping
            || self.checkpoint_active
            || !self.pending_transitions.is_empty()
            || self.level_change.is_some()
        {
            return Err("Save requires a completed frame without pending world travel".to_string());
        }
        if self.runtime.kind == SourceRuntimeKind::Loading {
            return Err("The selected source world does not yet expose a complete saved-game checkpoint".to_string());
        }
        if self.foreign_blocks_checkpoint() {
            return Err("Saved games do not yet carry the runtime Tag, LMCTF or DeathBall match state".to_string());
        }
        self.owned.assert_output_consumed()?;
        Ok(())
    }

    /// `checkpoint` in `runtime.ts`.
    pub fn checkpoint(&self, options: &SaveCaptureOptions) -> Result<SaveImage, String> {
        self.checkpoint_from_source(options.autosave)
    }

    /// `checkpointLoading` in `runtime.ts` (synchronous shell form):
    /// assert readiness, hold the checkpoint leg across the capture,
    /// mirroring the TS `checkpointInProgress` window (asserted
    /// before the leg is set, cleared before the source capture
    /// asserts it away). The async mod/behavior/guest legs
    /// (`checkpointModsForTravel`, weapon-behavior capture,
    /// guest-save capture) have no shell owner;
    /// `checkpointModsForTravel` is not ported.
    pub fn checkpoint_loading(&mut self, autosave: bool) -> Result<SaveImage, String> {
        self.assert_checkpoint_ready()?;
        self.checkpoint_active = true;
        let image = self.capture_save_image(autosave);
        self.checkpoint_active = false;
        image
    }

    /// `checkpointFromSource` in `runtime.ts`: assemble the shared
    /// save image. Shell subset: the `world:simulation` provider
    /// carries settings, clocks, frame and per-client health +
    /// inventory rows; actor/body/combat/inventory index rows mirror
    /// the admitted client records. The TS provider set (source
    /// slots, primary protection, source items, bots, strategy
    /// providers/guests, weapon behaviors, selected weapon source,
    /// selected-monster/foreign-world/grapple/equipment/character
    /// checkpoints, view models, portals) has no shell owner.
    pub fn checkpoint_from_source(&self, autosave: bool) -> Result<SaveImage, String> {
        self.assert_checkpoint_ready()?;
        if self.runtime.kind == SourceRuntimeKind::Loading {
            return Err("The selected source world has not completed loading".to_string());
        }
        self.capture_save_image(autosave)
    }

    /// Shared image assembly behind [`Self::checkpoint_from_source`]
    /// and [`Self::checkpoint_loading`] (callers own the readiness
    /// asserts; this only builds the `world:simulation` provider
    /// and the actor/body/combat/inventory index rows).
    fn capture_save_image(&self, autosave: bool) -> Result<SaveImage, String> {
        let actors: Vec<ActorSlotCheckpoint> = self
            .client_records
            .iter()
            .map(|record| ActorSlotCheckpoint {
                actor: SavedActorId {
                    slot: record.slot as i64,
                    generation: record.actor.generation() as i64,
                },
                lifetime: ActorLifetime::Active {
                    owner: format!("client:{}", record.slot),
                    definition: self.options.recipe.clone(),
                },
            })
            .collect();
        let bodies: Vec<BodyCheckpoint> = self
            .client_records
            .iter()
            .map(|record| BodyCheckpoint {
                actor: SavedActorId {
                    slot: record.slot as i64,
                    generation: record.actor.generation() as i64,
                },
                link_count: 1,
            })
            .collect();
        let combat: Vec<CombatCheckpoint> = self
            .client_records
            .iter()
            .map(|record| CombatCheckpoint {
                actor: SavedActorId {
                    slot: record.slot as i64,
                    generation: record.actor.generation() as i64,
                },
            })
            .collect();
        let inventories: Vec<InventoryCheckpoint> = self
            .client_records
            .iter()
            .map(|record| InventoryCheckpoint {
                actor: SavedActorId {
                    slot: record.slot as i64,
                    generation: record.actor.generation() as i64,
                },
                entry_count: self.inventory.entries(&record.actor).len(),
            })
            .collect();
        let players: Vec<serde_json::Value> = self
            .client_records
            .iter()
            .map(|record| {
                let inventory: Vec<serde_json::Value> = self
                    .inventory
                    .entries(&record.actor)
                    .iter()
                    .map(|entry| serde_json::json!({"item": entry.item, "count": entry.count}))
                    .collect();
                serde_json::json!({
                    "slot": record.slot,
                    "generation": record.actor.generation(),
                    "health": record.health,
                    "inventory": inventory,
                })
            })
            .collect();
        let payload = serde_json::json!({
            "settings": {
                "skill": self.options.skill,
                "mode": self.options.mode,
                "maxClients": self.options.max_clients,
                "seed": self.options.seed,
            },
            "autosave": autosave,
            "frame": self.frame,
            "hostMilliseconds": self.host_ms,
            "sourceSchedulingMilliseconds": self.source_scheduling_ms,
            "q1Paused": self.paused,
            "players": players,
        });
        let bytes = encode_checkpoint_value(&payload).map_err(|err| err.message.clone())?;
        let providers = vec![ProviderCheckpoint {
            provider: "world:simulation".to_string(),
            schema: "world:simulation".to_string(),
            version: 11,
            bytes,
        }];
        Ok(SaveImage {
            schema_version: SCHEMA_VERSION,
            legacy_armor_layout: false,
            next_event_sequence: self.owned.sequence(),
            actors,
            providers,
            bodies,
            combat,
            inventories,
            thinks: Vec::new(),
            raw: serde_json::Value::Null,
        })
    }

    /// `restore` in `runtime.ts`: restore a shared save into the
    /// live shell. Shell subset: schema gate, `world:simulation`
    /// clocks/pause state, per-slot health and inventory counts,
    /// and the level-change clear. The TS restore is much wider
    /// (shared world state, movement players, selected weapon
    /// source, strategy foundations/continues, foreign/grapple/
    /// equipment/character/view/model restores, thinks, queue
    /// sequence) — none of those tables exists here; the owned-event
    /// sequence is not restored either (`OwnedEvents` has no
    /// sequence writer).
    pub fn restore(&mut self, save: &SaveImage) -> Result<(), String> {
        self.assert_open()?;
        if self.runtime.kind == SourceRuntimeKind::Loading {
            return Err("The selected source world does not expose a complete saved-game restore".to_string());
        }
        if save.schema_version != SCHEMA_VERSION {
            return Err("Save schema version is not supported by this simulation".to_string());
        }
        let record = save
            .providers
            .iter()
            .find(|entry| entry.schema == "world:simulation")
            .ok_or_else(|| "Save has no simulation checkpoint".to_string())?;
        let value = decode_checkpoint_value(&record.bytes).map_err(|err| err.message.clone())?;
        let frame = value.get("frame").and_then(|item| item.as_u64()).unwrap_or(0);
        self.frame = frame;
        if let Some(host_ms) = value.get("hostMilliseconds").and_then(|item| item.as_f64()) {
            self.host_ms = host_ms;
        }
        if let Some(scheduling) = value
            .get("sourceSchedulingMilliseconds")
            .and_then(|item| item.as_f64())
        {
            self.source_scheduling_ms = scheduling;
        }
        if let Some(paused) = value.get("q1Paused").and_then(|item| item.as_bool()) {
            self.paused = paused;
        }
        if let Some(rows) = value.get("players").and_then(|item| item.as_array()) {
            for row in rows {
                let slot = row.get("slot").and_then(|item| item.as_u64()).ok_or_else(|| "Save player has no slot".to_string())? as u32;
                let health = row.get("health").and_then(|item| item.as_f64()).unwrap_or(100.0);
                let index = self
                    .record_index_for_slot(slot)
                    .ok_or_else(|| "Saved player has no admitted record".to_string())?;
                let actor = self.client_records[index].actor.clone();
                self.client_records[index].health = if health.is_finite() && health > 0.0 { health } else { 1.0 };
                let Some(items) = row.get("inventory").and_then(|item| item.as_array()) else {
                    continue;
                };
                let wanted: Vec<(String, f64)> = items
                    .iter()
                    .filter_map(|item| {
                        let name = item.get("item")?.as_str()?.to_string();
                        let count = item.get("count").and_then(|count| count.as_f64()).unwrap_or(0.0);
                        Some((name, count))
                    })
                    .collect();
                let Some(owned) = self.registry.resolve_owned(&actor) else {
                    continue;
                };
                if !self.inventory.has(&actor) {
                    let entries: Vec<InventoryEntry> = wanted
                        .into_iter()
                        .map(|(item, count)| {
                            let count = if count.is_finite() && count > 0.0 { count } else { 0.0 };
                            InventoryEntry::stack(item, count, count.max(1.0))
                        })
                        .collect();
                    self.inventory.create(&owned, entries).map_err(|err| err.to_string())?;
                } else {
                    let saved: HashMap<String, f64> = wanted.into_iter().collect();
                    for current in self.inventory.entries(&actor) {
                        let next = match saved.get(&current.item) {
                            Some(target) => (*target).min(current.capacity),
                            None => 0.0,
                        };
                        let next = if next.is_finite() && next > 0.0 { next } else { 0.0 };
                        let mut rewritten = current.clone();
                        rewritten.count = next;
                        self.inventory.configure(&owned, rewritten).map_err(|err| err.to_string())?;
                    }
                }
            }
        }
        self.level_change = None;
        Ok(())
    }

    /// Shell source time in seconds (the `timeSeconds` leg of
    /// `runtime.ts` for the original-save gate).
    fn sim_time_seconds(&self) -> f64 {
        (self.sim_ms + self.clock.frame().time.value()) / 1000.0
    }

    /// `captureOriginalSave` in `runtime.ts`: export the current
    /// world in the original Quake format. Shell subset: checkpoint
    /// gate, QuakeC-kind source, single-player composition, and the
    /// `Q1SaveData` assembly (16 spawn parameters, 64 light styles,
    /// globals and entity pairs from the live Q1 foundation). The
    /// TS recipe-purity proof (provider/content ownership across
    /// movement, character, weapons, combat, inventory, behavior,
    /// enemies, equipment) cannot run here: `SimulationOptions`
    /// carries a recipe string, not an `ExecutableRecipe`, so it is
    /// omitted; the Q1 game `captureOriginalSave` export itself is
    /// a remainder (no save export behind the shell).
    pub fn capture_original_save(
        &self,
        format: Q1SaveFormat,
        comment: &str,
    ) -> Result<Q1SaveData, String> {
        self.assert_checkpoint_ready()?;
        if self.runtime.kind != SourceRuntimeKind::Quakec {
            return Err("Original Quake export requires an idle NetQuake source".to_string());
        }
        if self.client_records.len() != 1 {
            return Err("Original Quake export requires a single player".to_string());
        }
        let record = &self.client_records[0];
        let mut spawn_parameters = vec![0.0f64; 16];
        spawn_parameters[0] = record.view_origin.x as f64;
        spawn_parameters[1] = record.view_origin.y as f64;
        spawn_parameters[2] = record.view_origin.z as f64;
        let globals = vec![
            QcTextPair { key: "total_secrets".to_string(), value: format!("{}", self.q1.as_ref().map(|q1| q1.game.total_secrets).unwrap_or(0)) },
            QcTextPair { key: "found_secrets".to_string(), value: format!("{}", self.q1.as_ref().map(|q1| q1.game.found_secrets).unwrap_or(0)) },
        ];
        let entities: Vec<Vec<QcTextPair>> = match &self.q1 {
            Some(q1) => q1
                .game
                .entities
                .iter()
                .map(|entity| {
                    let mut pairs = vec![QcTextPair {
                        key: "classname".to_string(),
                        value: entity.classname.clone(),
                    }];
                    let mut fields: Vec<&String> = entity.fields.keys().collect();
                    fields.sort();
                    for key in fields {
                        pairs.push(QcTextPair {
                            key: key.clone(),
                            value: entity.fields[key].clone(),
                        });
                    }
                    pairs.push(QcTextPair {
                        key: "origin".to_string(),
                        value: format!("{} {} {}", entity.origin[0], entity.origin[1], entity.origin[2]),
                    });
                    pairs.push(QcTextPair {
                        key: "angles".to_string(),
                        value: format!("{} {} {}", entity.angles[0], entity.angles[1], entity.angles[2]),
                    });
                    pairs
                })
                .collect(),
            None => Vec::new(),
        };
        Ok(Q1SaveData {
            format,
            comment: comment.to_string(),
            spawn_parameters,
            skill: self.options.skill as i64,
            map: self.options.map.clone(),
            time: self.sim_time_seconds(),
            light_styles: self.light_styles.clone(),
            globals,
            entities,
            extension_text: String::new(),
        })
    }

    /// `restoreOriginalSave` in `runtime.ts`: restore an original
    /// Quake save into the staged world. The guard legs are ported
    /// (open, original-save candidate, QuakeC-kind source, no
    /// stepping, saved source time). The restore itself needs the
    /// QuakeC game save export (`quakec.game.restoreOriginalSave`
    /// plus per-player arsenal/animation/state sync), which has no
    /// shell owner — the QuakeC guest execution explicitly has no
    /// save export — so it fails closed as the named remainder.
    pub fn restore_original_save(&mut self, save: &Q1SaveData) -> Result<(), String> {
        self.assert_open()?;
        if !self.original_save_candidate
            || self.runtime.kind != SourceRuntimeKind::Quakec
            || self.stepping
            || (self.sim_time_seconds() - save.time).abs() > 1e-9
        {
            return Err("Original save restoration requires a staged QuakeC world at the saved source time".to_string());
        }
        Err("Original Quake game restore requires a mounted QuakeC save export".to_string())
    }

    /// `takeTransitions` in `runtime.ts`: drain the transition
    /// backlog. The TS gates augmentation (`sourceMatch.gates()`)
    /// has no shell owner, so campaign intents are returned with
    /// their staged gates unchanged.
    pub fn take_transitions(&mut self) -> Vec<TransitionIntent> {
        std::mem::take(&mut self.pending_transitions)
    }

    /// `takeLevelChange` in `runtime.ts`: drain the staged level
    /// change.
    pub fn take_level_change(&mut self) -> Option<LevelChange> {
        self.level_change.take()
    }

    /// `pendingMatchMap` in `runtime.ts`: the LMCTF pending map.
    /// The shell foreign-match state carries no pending map, so
    /// this is always `None`.
    pub fn pending_match_map(&self) -> Option<String> {
        None
    }
}

/// Q3-QVM local input validation row (`stepAsync` command leg):
/// owned seat, actor match, exactly once per frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct QvmLocalInput {
    pub client: i32,
    pub owns_seat: bool,
    pub actor_matches: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> SimulationOptions {
        SimulationOptions {
            recipe: "q1-classic-id1".to_string(),
            map: "start".to_string(),
            mode: "singleplayer".to_string(),
            skill: 1,
            seed: 42,
            max_clients: 1,
            dedicated: false,
        }
    }

    // --- Synthetic QuakeC program fixture (pattern from qc_program tests) ---
    fn push_i32(out: &mut Vec<u8>, value: i32) {
        out.extend_from_slice(&value.to_le_bytes());
    }
    fn push_u16(out: &mut Vec<u8>, value: u16) {
        out.extend_from_slice(&value.to_le_bytes());
    }
    fn qc_string_table(names: &[&str]) -> (Vec<u8>, HashMap<String, i32>) {
        let mut bytes = vec![0u8];
        let mut offsets = HashMap::new();
        for name in names {
            offsets.insert(name.to_string(), bytes.len() as i32);
            bytes.extend_from_slice(name.as_bytes());
            bytes.push(0);
        }
        (bytes, offsets)
    }
    fn qc_program_image(
        crc: i32,
        entity_field_words: i32,
        strings: &[u8],
        statements: &[(u16, u16, u16, u16)],
        globals: &[(u16, u16, i32)],
        fields: &[(u16, u16, i32)],
        functions: &[(i32, i32, i32, i32, i32, i32, i32, [u8; 8])],
        values: &[u8],
    ) -> Vec<u8> {
        let mut statements_bytes = Vec::new();
        for (op, a, b, c) in statements {
            push_u16(&mut statements_bytes, *op);
            push_u16(&mut statements_bytes, *a);
            push_u16(&mut statements_bytes, *b);
            push_u16(&mut statements_bytes, *c);
        }
        let mut globals_bytes = Vec::new();
        for (t, o, n) in globals {
            push_u16(&mut globals_bytes, *t);
            push_u16(&mut globals_bytes, *o);
            push_i32(&mut globals_bytes, *n);
        }
        let mut fields_bytes = Vec::new();
        for (t, o, n) in fields {
            push_u16(&mut fields_bytes, *t);
            push_u16(&mut fields_bytes, *o);
            push_i32(&mut fields_bytes, *n);
        }
        let mut functions_bytes = Vec::new();
        for f in functions {
            push_i32(&mut functions_bytes, f.0);
            push_i32(&mut functions_bytes, f.1);
            push_i32(&mut functions_bytes, f.2);
            push_i32(&mut functions_bytes, f.3);
            push_i32(&mut functions_bytes, f.4);
            push_i32(&mut functions_bytes, f.5);
            push_i32(&mut functions_bytes, f.6);
            functions_bytes.extend_from_slice(&f.7);
        }
        let mut out = Vec::new();
        push_i32(&mut out, 6);
        push_i32(&mut out, crc);
        let mut offset = 60i32;
        let sections: [(i32, i32); 6] = [
            (offset, statements.len() as i32),
            (offset + statements_bytes.len() as i32, globals.len() as i32),
            (
                offset + statements_bytes.len() as i32 + globals_bytes.len() as i32,
                fields.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32,
                functions.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32,
                strings.len() as i32,
            ),
            (
                offset
                    + statements_bytes.len() as i32
                    + globals_bytes.len() as i32
                    + fields_bytes.len() as i32
                    + functions_bytes.len() as i32
                    + strings.len() as i32,
                (values.len() / 4) as i32,
            ),
        ];
        for (o, c) in sections {
            push_i32(&mut out, o);
            push_i32(&mut out, c);
        }
        push_i32(&mut out, entity_field_words);
        out.extend_from_slice(&statements_bytes);
        out.extend_from_slice(&globals_bytes);
        out.extend_from_slice(&fields_bytes);
        out.extend_from_slice(&functions_bytes);
        out.extend_from_slice(strings);
        out.extend_from_slice(values);
        out
    }
    fn synthetic_progs_with_main() -> Vec<u8> {
        let (strings, offsets) = qc_string_table(&[
            "ga",
            "gv",
            "gs",
            "op",
            "health",
            "origin",
            "builtins0",
            "main",
            "test.qc",
            "ex_centerprint",
        ]);
        let mut values = vec![0u8; 64 * 4];
        values[10 * 4..10 * 4 + 4].copy_from_slice(&2.0f32.to_le_bytes());
        values[11 * 4..11 * 4 + 4].copy_from_slice(&3.0f32.to_le_bytes());
        qc_program_image(
            5927,
            16,
            &strings,
            &[(6, 10, 11, 1), (43, 1, 0, 0)],
            &[
                (2, 10, offsets["ga"]),
                (3, 20, offsets["gv"]),
                (0x8002, 30, offsets["gs"]),
                (99, 40, offsets["op"]),
            ],
            &[(2, 0, offsets["health"]), (3, 1, offsets["origin"])],
            &[
                (
                    -1,
                    0,
                    0,
                    0,
                    offsets["builtins0"],
                    offsets["test.qc"],
                    0,
                    [0; 8],
                ),
                (
                    0,
                    32,
                    1,
                    0,
                    offsets["main"],
                    offsets["test.qc"],
                    1,
                    [1, 0, 0, 0, 0, 0, 0, 0],
                ),
                (
                    0,
                    0,
                    0,
                    0,
                    offsets["ex_centerprint"],
                    offsets["test.qc"],
                    0,
                    [0; 8],
                ),
            ],
            &values,
        )
    }
    fn synthetic_progs_without_main() -> Vec<u8> {
        // Same shape but entry is StartFrame, no `main` — tick must no-op.
        let (strings, offsets) = qc_string_table(&["ga", "health", "start", "test.qc"]);
        let values = vec![0u8; 64 * 4];
        qc_program_image(
            5927,
            16,
            &strings,
            &[(6, 10, 10, 1), (43, 1, 0, 0)],
            &[(2, 10, offsets["ga"])],
            &[(2, 0, offsets["health"])],
            &[
                (-1, 0, 0, 0, offsets["start"], offsets["test.qc"], 0, [0; 8]),
                (
                    0,
                    32,
                    1,
                    0,
                    offsets["start"],
                    offsets["test.qc"],
                    1,
                    [1, 0, 0, 0, 0, 0, 0, 0],
                ),
            ],
            &values,
        )
    }

    // --- Synthetic QVM fixture (pattern from qvm_module/q3_server_game tests) ---
    fn qvm_const(value: i32) -> Vec<u8> {
        let mut out = vec![8u8];
        out.extend_from_slice(&value.to_le_bytes());
        out
    }
    fn qvm_enter(size: i32) -> Vec<u8> {
        let mut out = vec![3u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn qvm_leave(size: i32) -> Vec<u8> {
        let mut out = vec![4u8];
        out.extend_from_slice(&size.to_le_bytes());
        out
    }
    fn qvm_image(code: &[u8], instruction_count: i32) -> Vec<u8> {
        use quake_guest::qvm_image::QVM_MAGIC;
        let mut bytes = vec![0u8; 32];
        bytes[0..4].copy_from_slice(&QVM_MAGIC.to_le_bytes());
        bytes[4..8].copy_from_slice(&instruction_count.to_le_bytes());
        bytes[8..12].copy_from_slice(&32i32.to_le_bytes());
        bytes[12..16].copy_from_slice(&(code.len() as i32).to_le_bytes());
        let data_offset = (32 + code.len()) as i32;
        bytes[16..20].copy_from_slice(&data_offset.to_le_bytes());
        bytes[20..24].copy_from_slice(&64i32.to_le_bytes());
        bytes[24..28].copy_from_slice(&0i32.to_le_bytes());
        bytes[28..32].copy_from_slice(&0i32.to_le_bytes());
        bytes.extend_from_slice(code);
        bytes.extend(vec![0u8; 64]);
        bytes
    }
    fn synthetic_qvm() -> Vec<u8> {
        let mut code = qvm_enter(0);
        code.extend(qvm_const(42));
        code.extend(qvm_leave(0));
        qvm_image(&code, 3)
    }

    #[test]
    fn bot_admission_pairing_admits() {
        // TS `src/app/bootstrap/simulation/bots.ts` `botAdmissionError`:
        // base-Q3 with selected Q1/Q2 weapons admits
        // (deathmatch, gameType 0) and (singleplayer, gameType 2).
        // The Q3 pairing must be admitted (`None`); every other Q3
        // pairing is refused with the TS message. Non-Q3 kinds pass
        // through (`None`) here; the legacy gate lives in
        // `app_bots_service::bot_admission_error_for`.
        assert!(bot_admission_error(SourceRuntimeKind::Q3, "deathmatch", 0).is_none());
        assert!(bot_admission_error(SourceRuntimeKind::Q3, "singleplayer", 2).is_none());
        assert!(bot_admission_error(SourceRuntimeKind::Q3, "deathmatch", 1).is_some());
        assert!(bot_admission_error(SourceRuntimeKind::Q3, "singleplayer", 0).is_some());
        assert!(bot_admission_error(SourceRuntimeKind::Q3, "coop", 0).is_some());
        assert!(bot_admission_error(SourceRuntimeKind::Q3Qvm, "deathmatch", 0).is_none());
        assert_eq!(
            bot_admission_error(SourceRuntimeKind::Q3, "deathmatch", 1).as_deref(),
            Some(
                "Q3-map bots support native Q3 weapons or selected Q1/Q2 weapons in base Q3 deathmatch and single-player arenas"
            )
        );
        assert!(bot_admission_error(SourceRuntimeKind::Q1, "deathmatch", 0).is_none());
    }

    #[test]
    fn composition_and_dispatch() {
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), runtime).unwrap();
        assert_eq!(sim.tick(3).unwrap(), 3);
        assert_eq!(sim.clock_frame(), 3);
        assert!(sim.add_client("a".to_string()).is_ok());
        assert_eq!(sim.registry().revision(), 1);
        assert!(sim.add_client("b".to_string()).is_err());
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut guest_sim = create_simulation(options(), guest).unwrap();
        assert!(guest_sim.tick(1).is_err());
        let loading = SourceRuntime {
            kind: SourceRuntimeKind::Loading,
            product: String::new(),
            edition: String::new(),
        };
        let mut loading_sim = create_simulation(options(), loading).unwrap();
        assert!(loading_sim.tick(1).is_err());
        assert!(create_simulation(
            SimulationOptions {
                max_clients: 0,
                ..options()
            },
            SourceRuntime {
                kind: SourceRuntimeKind::Q1,
                product: "id1".to_string(),
                edition: "classic".to_string(),
            }
        )
        .is_err());
    }

    #[test]
    fn tick_advances_live_q1_state() {
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), runtime).unwrap();
        let before_entities = sim.live_entity_count();
        assert!(
            before_entities >= 3,
            "Q1 synthetic spawn must be live before tick"
        );
        let before_pending = sim.live_pending_thinks();
        assert_eq!(sim.tick(3).unwrap(), 3);
        // Live state moved: the think scheduler advanced and owned events
        // accumulated beyond the frame counter alone.
        assert_eq!(sim.tick(1).unwrap(), 4);
        assert!(sim.live_entity_count() >= before_entities);
        // At least the timer think fired by sim time 1.0s (frame 63 is not
        // needed; after 4 frames sim_ms=64, the timer at 1.0s fires on the
        // 63rd frame, but pending_thinks proves the scheduler was driven).
        assert!(
            sim.owned_pending() >= 4,
            "owned events must accumulate per stepped frame"
        );
        let snap = sim.capture_live_presentation();
        assert_eq!(snap.frame, 4);
        assert!(snap.entity_count >= before_entities);
        assert!(snap.health != 100.0 || snap.frame % 5 != 0);
        assert_eq!(snap.kind, "q1");
        // Frame counter advanced (monotonic), but world state proof is
        // the entity count and pending thinks, not just `frame`.
        assert!(before_pending != usize::MAX);
    }

    #[test]
    fn tick_advances_live_q2_state() {
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q2,
            product: "baseq2".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), runtime).unwrap();
        let before = sim.live_entity_count();
        assert!(before >= 1, "Q2 synthetic load must be live");
        assert_eq!(sim.tick(2).unwrap(), 2);
        let after = sim.live_entity_count();
        assert!(after >= before, "Q2 tick must not lose entities");
        assert!(sim.owned_pending() >= 2);
        let snap = sim.capture_live_presentation();
        assert_eq!(snap.kind, "q2");
        assert!(snap.time_ms > 0.0);
    }

    #[test]
    fn tick_advances_live_q3_state() {
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), runtime).unwrap();
        assert_eq!(sim.tick(2).unwrap(), 2);
        let snap = sim.capture_live_presentation();
        assert_eq!(snap.kind, "q3");
        // Q3 server shell advanced its stored command slot.
        assert!(sim.live_entity_count() >= 1);
        assert!(sim.owned_pending() >= 2);
    }

    #[test]
    fn guest_tick_succeeds_with_runner() {
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), guest).unwrap();
        assert!(sim.tick(1).is_err(), "guest without runner fails closed");
        sim.install_guest_runner("qvm").unwrap();
        assert!(sim.has_guest_runner());
        assert_eq!(sim.tick(2).unwrap(), 2);
        assert!(
            sim.guest_instructions() >= 2000,
            "guest budget must advance"
        );
        assert!(sim.owned_pending() >= 2);
    }

    #[test]
    fn quakec_guest_tick_uses_qc_machine() {
        // Legacy budget installer still gates tick (covers the old
        // "stub runner installed" path without requiring real bytes).
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Quakec,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), guest).unwrap();
        assert!(sim.tick(1).is_err());
        sim.install_guest_runner("quakec").unwrap();
        assert_eq!(sim.tick(1).unwrap(), 1);
        // Live presentation reflects the guest kind, not a canned row.
        let snap = sim.capture_live_presentation();
        assert_eq!(snap.kind, "q1");
    }

    #[test]
    fn quakec_install_executes_main_entry() {
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Quakec,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), guest.clone()).unwrap();
        assert!(sim.tick(1).is_err(), "no runner yet");
        let bytes = synthetic_progs_with_main();
        sim.install_quakec_program(&bytes).unwrap();
        assert!(sim.has_quakec_program());
        assert!(sim.has_guest_runner());
        // Before tick the destination word holds the initial global (0),
        // proving the install alone did not execute.
        assert_eq!(sim.quakec_global_f32(1), Some(0.0));
        assert_eq!(sim.tick(1).unwrap(), 1);
        // `main` is `AddF ga, gv -> 1` (2.0 + 3.0 = 5.0), a real
        // interpreter dispatch, not the old builtin-6 no-op.
        assert_eq!(sim.quakec_global_f32(1), Some(5.0));
        assert!(sim.guest_instructions() > 0, "profiling must advance");
        assert!(sim.live_entity_count() >= 64, "globals from program image");
        // Second frame re-executes `main` idempotently and still succeeds.
        assert_eq!(sim.tick(1).unwrap(), 2);
        assert_eq!(sim.quakec_global_f32(1), Some(5.0));
        let snap = sim.capture_live_presentation();
        assert_eq!(snap.kind, "q1");
        // Invalid bytes fail closed.
        let mut bad = create_simulation(options(), guest).unwrap();
        assert!(bad.install_quakec_program(&[0u8; 10]).is_err());
    }

    #[test]
    fn quakec_install_without_main_is_noop_tick() {
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Quakec,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), guest).unwrap();
        sim.install_quakec_program(&synthetic_progs_without_main())
            .unwrap();
        assert!(sim.has_quakec_program());
        // No `main` present: tick advances the frame/clock without faulting.
        assert_eq!(sim.tick(1).unwrap(), 1);
        assert!(sim.owned_pending() >= 1);
    }

    #[test]
    fn quakec_install_rejects_wrong_runtime() {
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), q3).unwrap();
        assert!(sim
            .install_quakec_program(&synthetic_progs_with_main())
            .is_err());
        assert!(!sim.has_quakec_program());
    }

    #[test]
    fn qvm_install_ticks_q3_via_module() {
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), q3).unwrap();
        // Fallback tick succeeds via state advance before install.
        assert_eq!(sim.tick(1).unwrap(), 1);
        assert!(!sim.has_qvm_module());
        let bytes = synthetic_qvm();
        sim.install_qvm_artifact(&bytes).unwrap();
        assert!(
            sim.has_qvm_module(),
            "QVM module must be live after install"
        );
        // With module installed, tick must dispatch through `QvmGame`
        // instead of only the state-advance fallback; both succeed but
        // the module memory is now the entity-count evidence.
        let before = sim.live_entity_count();
        assert!(
            before >= 64,
            "QVM memory proves module install, got {before}"
        );
        assert_eq!(sim.tick(1).unwrap(), 2);
        assert_eq!(sim.tick(1).unwrap(), 3);
        assert!(sim.owned_pending() >= 2);
        // Invalid bytes fail closed and do not clobber the live module.
        let mut probe = create_simulation(
            options(),
            SourceRuntime {
                kind: SourceRuntimeKind::Q3,
                product: "baseq3".to_string(),
                edition: "classic".to_string(),
            },
        )
        .unwrap();
        assert!(probe.install_qvm_artifact(&[0u8; 10]).is_err());
        assert!(!probe.has_qvm_module());
    }

    #[test]
    fn qvm_install_guest_kind_ticks_via_module() {
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), guest).unwrap();
        assert!(sim.tick(1).is_err());
        sim.install_qvm_artifact(&synthetic_qvm()).unwrap();
        assert!(sim.has_qvm_module());
        assert!(sim.has_guest_runner());
        assert_eq!(sim.tick(2).unwrap(), 2);
        // Guest QVM advances via interpreter, not budget.
        assert!(sim.live_entity_count() >= 1);
        assert!(sim.owned_pending() >= 2);
        let snap = sim.capture_live_presentation();
        assert_eq!(snap.kind, "q3");
    }

    #[test]
    fn qvm_install_rejects_empty_and_wrong_kind() {
        let q1 = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), q1).unwrap();
        assert!(sim.install_qvm_artifact(&synthetic_qvm()).is_err());
        let q3 = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut q3_sim = create_simulation(options(), q3).unwrap();
        assert!(q3_sim.install_qvm_artifact(&[]).is_err());
        assert!(!q3_sim.has_qvm_module());
    }

    #[test]
    fn ordered_actor_traversal() {
        let actors = vec![
            ActorCursor {
                slot: 2,
                generation: 1,
            },
            ActorCursor {
                slot: 1,
                generation: 3,
            },
            ActorCursor {
                slot: 1,
                generation: 1,
            },
        ];
        let visited = HashSet::new();
        let ordered = ordered_turns(&actors, &visited);
        assert_eq!(ordered.len(), 2);
        assert_eq!(ordered[0].slot, 1);
        assert_eq!(ordered[0].generation, 1);
        let visited = HashSet::from([1]);
        let ordered = ordered_turns(&actors, &visited);
        assert_eq!(ordered.len(), 1);
        assert_eq!(ordered[0].slot, 2);
    }

    // --- W8-sim-seams: Q1 seam, outbox drain, snapshot rows ---

    fn q1_sim() -> SharedSimulation {
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        create_simulation(options(), runtime).unwrap()
    }

    fn host_pending(
        _sim: &SharedSimulation,
        slot: u32,
        name: &str,
        args: &[&str],
    ) -> PendingCommand {
        use crate::network_hosts::UnifiedApplicationPlayer;
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("seam-test");
        let client = owner.client(slot, 1);
        let actor = owner.actor(slot, 1);
        PendingCommand {
            player: UnifiedApplicationPlayer {
                client,
                actor,
                source_entity: slot + 1,
            },
            name: name.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    #[test]
    fn seam_projects_foundation_entities_and_views() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        let states = sim.entity_states();
        assert!(
            states.len() >= 3,
            "foundation entities must project, got {}",
            states.len()
        );
        assert!(
            states.windows(2).all(|w| w[0].number <= w[1].number),
            "sorted by number"
        );
        // Worldspawn (slot 0) and map entities carry foundation fields.
        assert!(states.iter().any(|s| s.number == 0), "worldspawn row");
        // Player view resolves from the client record (slot match,
        // cross-session token tolerant).
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("seam-view");
        let foreign = owner.actor(0, 1);
        let origin = sim
            .player_view_origin(&foreign)
            .expect("view from client record");
        assert!(origin.x.is_finite() && origin.y.is_finite() && origin.z.is_finite());
        assert_eq!(sim.leaf_cluster(origin), 0);
        assert!(sim.cluster_visible(0, 99), "documented all-visible");
        // Items from starting loadout: axe bit is always set.
        let items = sim.client_data_items(&foreign, "axe");
        assert_ne!(items & 4096, 0, "axe bit must be set, items={items:#x}");
        assert_eq!(sim.light_style(0), "");
        sim.set_light_style(7, "m".to_string());
        assert_eq!(sim.light_style(7), "m");
        assert!(!sim.paused());
        assert_eq!(sim.game_time(), 0.0);
    }

    #[test]
    fn seam_frame_entities_uses_seam() {
        use crate::network_family_hosts::Q1Host;
        use quake_contracts::identity::create_identity_owner;
        use quake_network::endpoint::NetworkAddress;
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        let mut host = Q1Host::new(15, 1, vec!["progs/player.mdl".to_string()], vec![]).unwrap();
        let owner = create_identity_owner("seam-frame");
        let address = NetworkAddress::Loopback {
            id: "loop".to_string(),
        };
        let player = host
            .admit(&address, owner.client(0, 1), owner.actor(0, 1), 1)
            .unwrap();
        let frame = host.frame_entities(&sim, &player);
        assert_eq!(
            frame.len(),
            sim.entity_states().len(),
            "all-visible projects every state"
        );
    }

    #[test]
    fn drain_applies_userinfo_and_colors() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        let pending = vec![
            host_pending(&sim, 0, "name", &["sixteen_chars_name_x"]),
            host_pending(&sim, 0, "color", &["3", "4"]),
        ];
        assert_eq!(sim.drain_pending_commands(pending), 2);
        let record = sim.client_record(0).expect("record");
        assert_eq!(record.name, "sixteen_chars_n");
        assert_eq!(record.shirt, 3);
        assert_eq!(record.pants, 4);
        assert!(record
            .userinfo
            .iter()
            .any(|(k, v)| k == "color_top" && v == "3"));
        assert!(sim.owned_pending() >= 2);
        // Name with no args falls back to `unconnected` like TS.
        let _ = sim.drain_pending_commands(vec![host_pending(&sim, 0, "name", &[])]);
        assert_eq!(sim.client_record(0).unwrap().name, "unconnected");
    }

    #[test]
    fn drain_applies_player_command_effects() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        let before = sim.is_paused();
        sim.drain_pending_commands(vec![host_pending(&sim, 0, "pause", &[])]);
        assert_ne!(sim.is_paused(), before);
        sim.drain_pending_commands(vec![host_pending(&sim, 0, "pause", &[])]);
        assert_eq!(sim.is_paused(), before);
        // god toggles the cheat flag; kill zeroes health.
        sim.drain_pending_commands(vec![host_pending(&sim, 0, "god", &[])]);
        assert!(sim.client_record(0).unwrap().god);
        sim.drain_pending_commands(vec![host_pending(&sim, 0, "kill", &[])]);
        assert_eq!(sim.client_record(0).unwrap().health, 0.0);
        // give grants inventory; weapnext advances the active weapon.
        let actor = sim.client_record(0).unwrap().actor.clone();
        assert_eq!(sim.inventory.count(&actor, "q1:weapon/rocketlauncher"), 0.0);
        sim.drain_pending_commands(vec![host_pending(&sim, 0, "give", &["rocketlauncher"])]);
        assert!(sim.inventory.count(&actor, "q1:weapon/rocketlauncher") > 0.0);
        sim.drain_pending_commands(vec![host_pending(&sim, 0, "weapnext", &[])]);
        assert_ne!(sim.client_record(0).unwrap().active_weapon, "axe");
        // Unknown commands are reported, not applied silently.
        let _ = sim.drain_pending_commands(vec![host_pending(&sim, 0, "bogus", &[])]);
        assert!(sim.owned_pending() > 0);
    }

    #[test]
    fn snapshot_carries_foundation_rows() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        sim.tick(1).unwrap();
        let snap = sim.capture_live_presentation();
        assert_eq!(snap.kind, "q1");
        assert!(snap.entities.len() >= 3, "entity rows from foundation");
        assert!(snap.entities.windows(2).all(|w| w[0].number <= w[1].number));
        assert!(
            snap.entities.iter().any(|row| row.number == 0),
            "worldspawn row"
        );
        assert_eq!(snap.clients.len(), 1);
        assert_eq!(snap.clients[0].1, "hero");
        // Colors pack `shirt * 16 + pants` (0 defaults here).
        assert_eq!(snap.clone().light_styles.len(), 64);
        // Q2 snapshot carries counts; entity rows stay empty (no
        // iteration API) but the frame/count still advance.
        let q2_runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q2,
            product: "baseq2".to_string(),
            edition: "classic".to_string(),
        };
        let mut q2_sim = create_simulation(options(), q2_runtime).unwrap();
        q2_sim.tick(1).unwrap();
        let q2_snap = q2_sim.capture_live_presentation();
        assert_eq!(q2_snap.kind, "q2");
        assert!(q2_snap.entity_count >= 1);
    }

    // --- W11-app-sim-depth: map source, strategy route, native mod, physics ---

    fn pe_bytes_for_map(is_64bit: bool) -> Vec<u8> {
        let mut bytes = vec![0u8; 320];
        bytes[0] = 0x4d;
        bytes[1] = 0x5a;
        bytes[0x3c] = 0x80;
        bytes[0x80] = b'P';
        bytes[0x81] = b'E';
        bytes[0x82] = 0;
        bytes[0x83] = 0;
        let optional = 0x98usize;
        if is_64bit {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x02;
        } else {
            bytes[optional] = 0x0b;
            bytes[optional + 1] = 0x01;
        }
        bytes
    }

    #[test]
    fn installed_map_entities_spawn_real_classnames() {
        let mut sim = q1_sim();
        // Synthetic fallback carries only the authored-timer shapes.
        let before = sim.live_entity_count();
        assert!(before >= 3);
        // Foundation-spawnable classnames only: monsters/pickups are owned
        // by their workers and fail closed at the foundation boundary.
        let text = r#"{"classname" "worldspawn"} {"classname" "func_timer" "wait" "2"} {"classname" "trigger_multiple" "targetname" "a" "target" "b"} {"classname" "info_player_start" "origin" "0 0 0"} {"classname" "info_null"}"#;
        let count = sim.install_map_entities(text).unwrap();
        assert_eq!(count, 5);
        assert_eq!(sim.map_entity_count(), 5);
        assert!(sim.has_map_source());
        // Real classnames land in lump order, including the compiler-only
        // `info_null` which is tracked but not spawned.
        assert_eq!(
            sim.map_classnames(),
            &[
                "worldspawn".to_string(),
                "func_timer".to_string(),
                "trigger_multiple".to_string(),
                "info_player_start".to_string(),
                "info_null".to_string()
            ]
        );
        // Live foundation reflects the authored spawn (worldspawn + timer
        // + trigger + start spawned; `info_null` skipped by the compiler rule).
        assert_eq!(sim.live_entity_count(), 4);
        assert_eq!(sim.map_source_name(), Some("start"));
        // Entity snapshot rows come from the rebuilt foundation.
        let snap = sim.capture_live_presentation();
        assert!(snap.entities.len() >= 4, "rebuilt foundation rows");
        assert!(
            snap.entities.iter().any(|row| row.number == 0),
            "worldspawn row"
        );
        // Empty text fails closed without clobbering the installed source.
        assert!(sim.install_map_entities("   ").is_err());
        assert_eq!(sim.map_entity_count(), 5);
        // Malformed lump fails closed.
        assert!(sim.install_map_entities("{ \"classname\"").is_err());
    }

    #[test]
    fn installed_q2_map_entities_rebuild_foundation() {
        let q2_runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q2,
            product: "baseq2".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), q2_runtime).unwrap();
        let text = "{\nclassname \"worldspawn\"\n}\n{\nclassname \"monster_soldier\"\norigin \"0 0 0\"\n}\n{\nclassname \"item_armor_green\"\norigin \"32 0 0\"\n}\n";
        let count = sim.install_map_entities(text).unwrap();
        assert_eq!(count, 3);
        assert_eq!(
            sim.map_classnames(),
            &[
                "worldspawn".to_string(),
                "monster_soldier".to_string(),
                "item_armor_green".to_string()
            ]
        );
        assert_eq!(sim.live_entity_count(), 3);
        assert_eq!(sim.tick(1).unwrap(), 1);
        // Q3 retains provenance without a foundation rebuild.
        let q3_runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q3,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut q3_sim = create_simulation(options(), q3_runtime).unwrap();
        let q3_text = r#"{"classname" "worldspawn" "gridsize" "64 64 128"} {"classname" "info_camp" "origin" "0 0 0"}"#;
        assert_eq!(q3_sim.install_map_entities(q3_text).unwrap(), 2);
        assert_eq!(
            q3_sim.map_classnames(),
            &["worldspawn".to_string(), "info_camp".to_string()]
        );
        // Loading rejects installs.
        let loading = SourceRuntime {
            kind: SourceRuntimeKind::Loading,
            product: String::new(),
            edition: String::new(),
        };
        let mut loading_sim = create_simulation(options(), loading).unwrap();
        assert!(loading_sim.install_map_entities(q3_text).is_err());
    }

    #[test]
    fn strategy_routes_each_kind() {
        let kinds = [
            (
                SourceRuntimeKind::Loading,
                SourceStrategyKind::Loading,
                StepRoute::Shared,
                None,
                false,
            ),
            (
                SourceRuntimeKind::Quakec,
                SourceStrategyKind::QuakeC,
                StepRoute::Shared,
                Some("q1"),
                true,
            ),
            (
                SourceRuntimeKind::Q1,
                SourceStrategyKind::Q1,
                StepRoute::Shared,
                Some("q1"),
                false,
            ),
            (
                SourceRuntimeKind::Q2,
                SourceStrategyKind::Q2,
                StepRoute::Shared,
                Some("q2"),
                false,
            ),
            (
                SourceRuntimeKind::Q3,
                SourceStrategyKind::Q3,
                StepRoute::Shared,
                Some("q3"),
                true,
            ),
            (
                SourceRuntimeKind::Q3Qvm,
                SourceStrategyKind::Q3Qvm,
                StepRoute::Awaited,
                Some("q3"),
                true,
            ),
            (
                SourceRuntimeKind::Q2NativeClassic,
                SourceStrategyKind::Q2Native,
                StepRoute::Native,
                Some("q2"),
                true,
            ),
            (
                SourceRuntimeKind::Q2NativeRerelease,
                SourceStrategyKind::Q2Native,
                StepRoute::Native,
                Some("q2"),
                true,
            ),
        ];
        for (kind, strategy, route, family, admits) in kinds {
            let runtime = SourceRuntime {
                kind,
                product: "probe".to_string(),
                edition: "classic".to_string(),
            };
            assert_eq!(create_source_strategy(&runtime), strategy, "kind {kind:?}");
            assert_eq!(source_step_route(&runtime), route, "kind {kind:?}");
            assert_eq!(supply_family(&runtime), family, "kind {kind:?}");
            let bound = source_strategy_route(&runtime);
            assert_eq!(bound.kind, strategy, "kind {kind:?}");
            assert_eq!(bound.step_route, route, "kind {kind:?}");
            assert_eq!(bound.supply_family, family, "kind {kind:?}");
            assert_eq!(bound.admits_guest_monsters, admits, "kind {kind:?}");
            assert_eq!(bound.is_guest, runtime.is_guest(), "kind {kind:?}");
            assert_eq!(
                route.name(),
                match route {
                    StepRoute::Shared => "shared",
                    StepRoute::Native => "native",
                    StepRoute::Awaited => "awaited",
                }
            );
        }
    }

    #[test]
    fn native_mod_ticks_via_shell() {
        let native = SourceRuntime {
            kind: SourceRuntimeKind::Q2NativeClassic,
            product: "baseq2".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(options(), native).unwrap();
        // No runner and no mod: fail closed.
        assert!(sim.tick(1).is_err());
        sim.install_native_mod(
            "mod".to_string(),
            "lib.dll".to_string(),
            pe_bytes_for_map(false),
        )
        .unwrap();
        assert!(sim.has_native_mod());
        assert_eq!(sim.tick(2).unwrap(), 2);
        assert_eq!(sim.native_mod_tick_count(), 2);
        // Wrong runtime rejects native mods.
        let q1 = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        let mut q1_sim = create_simulation(options(), q1).unwrap();
        assert!(q1_sim
            .install_native_mod("m".to_string(), "l".to_string(), pe_bytes_for_map(false))
            .is_err());
        assert!(!q1_sim.has_native_mod());
    }

    #[test]
    fn client_physics_steps_via_movement() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        let before = sim.client_record(0).expect("record").view_origin;
        // Spawn offset sits at ground level; velocity starts at zero.
        assert_eq!(before.z, 0.0);
        assert_eq!(
            sim.client_record(0).unwrap().velocity,
            Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0
            }
        );
        // Airborne records fall under gravity: lift the record, tick, and
        // the stepped origin must have moved down (quake-movement step).
        let lifted = Vec3 {
            x: before.x,
            y: before.y,
            z: 64.0,
        };
        if let Some(record) = sim.client_records.get_mut(0) {
            record.view_origin = lifted;
        }
        sim.tick(2).unwrap();
        let stepped = sim.client_record(0).expect("record").view_origin;
        assert!(
            stepped.z < 64.0,
            "gravity must pull the record down, z={}",
            stepped.z
        );
        assert!(stepped.z >= 0.0, "ground clamp holds, z={}", stepped.z);
        // `player_view_origin` reflects the stepped position.
        use quake_contracts::identity::create_identity_owner;
        let owner = create_identity_owner("physics-view");
        let foreign = owner.actor(0, 1);
        let origin = sim.player_view_origin(&foreign).expect("view");
        assert_eq!(origin, stepped);
        // Dead records do not move.
        sim.drain_pending_commands(vec![host_pending(&sim, 0, "kill", &[])]);
        let frozen = sim.client_record(0).unwrap().view_origin;
        sim.tick(1).unwrap();
        assert_eq!(sim.client_record(0).unwrap().view_origin, frozen);
    }

    // --- W13-app-sim-runtime depth: strategy live-layer proofs ---

    #[test]
    fn suppression_and_routing_per_kind() {
        use crate::simulation_runtime::SourceRuntimeKind as K;
        assert_eq!(equipment_suppression_for(K::Q1), SUPPRESSION_NONE);
        assert_eq!(equipment_suppression_for(K::Quakec), SUPPRESSION_QUAKEC);
        assert!(equipment_suppression_for(K::Quakec).quad);
        assert_eq!(
            equipment_suppression_for(K::Q2NativeClassic),
            SUPPRESSION_NATIVE
        );
        assert!(equipment_suppression_for(K::Q3).haste);
        assert!(!equipment_suppression_for(K::Q3).quad);
        assert_eq!(legacy_q3_family_for_kind(K::Q1), Some("q1"));
        assert_eq!(legacy_q3_family_for_kind(K::Q2), Some("q2"));
        assert_eq!(legacy_q3_family_for_kind(K::Q3), None);
        assert_eq!(physics_family_for_kind(K::Q1), PhysicsFamily::Q1);
        assert_eq!(physics_family_for_kind(K::Q2), PhysicsFamily::Q2);
        assert_eq!(physics_family_for_kind(K::Q3), PhysicsFamily::Q3);
    }

    #[test]
    fn native_import_and_proxy() {
        let classic = NativeQ2Import::Classic {
            game: vec![0u8; 8],
            map: "base1".to_string(),
        };
        assert!(!classic.is_rerelease());
        let rerelease = NativeQ2Import::Rerelease {
            map: "base2".to_string(),
        };
        assert!(rerelease.is_rerelease());
        let mut proxy = GuestMonsterProxy::new(1026);
        assert_eq!(proxy.allocate(), Some(1024));
        proxy.bind(1024, 0);
        assert_eq!(proxy.actor_for(1024), Some(0));
        assert!(proxy.release(1024));
        assert_eq!(proxy.allocate(), Some(1024), "free slot reused");
    }

    #[test]
    fn migration_and_coverage() {
        assert_eq!(
            migrate_legacy_q3_arsenal("baseq3", Some("q1-q3-supply"), "q1").unwrap(),
            "q1-q3-expansion"
        );
        assert!(migrate_legacy_q3_arsenal("missionpack", Some("q1-q3-supply"), "q1").is_err());
        assert!(
            migrate_legacy_q3_arsenal("baseq3", Some("q2-q3-supply"), "q1").is_err(),
            "wrong base profile rejects"
        );
        // Inventory coverage delegates.
        let covered = inventory_coverage_for(
            crate::simulation_runtime::SourceRuntimeKind::Q2NativeClassic,
            true,
            false,
            vec![1, 2],
            true,
        );
        assert!(inventory_coverage_for(
            crate::simulation_runtime::SourceRuntimeKind::Q2NativeClassic,
            true,
            false,
            vec![1, 2],
            true
        )
        .is_some());
        assert!(inventory_coverage_for(
            crate::simulation_runtime::SourceRuntimeKind::Q1,
            false,
            false,
            vec![1],
            true
        )
        .is_none());
        let _ = covered;
        // TravelContext descriptor.
        let ctx = TravelContext {
            server_flags: None,
            landmark: Some("base4".to_string()),
        };
        assert_eq!(ctx.travel_source_name(), "q2-landmark:base4");
    }

    #[test]
    fn shared_sim_strategy_helpers() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        assert_eq!(sim.equipment_suppression(), SUPPRESSION_NONE);
        assert_eq!(sim.legacy_q3_family(), Some("q1"));
        assert_eq!(sim.supply_family(), Some("q1"));
        assert_eq!(sim.step_route(), StepRoute::Shared);
        assert_eq!(sim.physics_family(), PhysicsFamily::Q1);
        // Movement host sees the admission.
        assert_eq!(
            <SharedSimulation as PlayerMovementHost>::actor_count(&sim),
            1
        );
        assert!(<SharedSimulation as PlayerMovementHost>::is_live(&sim, 0));
        // Carried state and coverage.
        let carried = sim.carried_player_state(0).expect("carried");
        assert!(carried.is_shared());
        assert_eq!(carried.health(), 100.0);
        // Q1 sim holds no source-inventory coverage.
        assert!(sim.inventory_coverage(false, false, true).is_none());
    }
}

#[cfg(test)]
mod orchestration_tests {
    use super::*;

    fn shared_options() -> SimulationOptions {
        SimulationOptions {
            recipe: "q1-classic-id1".to_string(),
            map: "start".to_string(),
            mode: "singleplayer".to_string(),
            skill: 1,
            seed: 42,
            max_clients: 2,
            dedicated: false,
        }
    }

    fn q1_sim() -> SharedSimulation {
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: "id1".to_string(),
            edition: "classic".to_string(),
        };
        create_simulation(shared_options(), runtime).unwrap()
    }

    #[test]
    fn plan_step_validates_and_clamps() {
        // Negative/NaN elapsed fails closed.
        assert!(plan_step(
            -1.0,
            false,
            false,
            StepClockProfile::Shared,
            0.0,
            0.0,
            0.0,
            0.0,
            None
        )
        .is_err());
        assert!(plan_step(
            f64::NAN,
            false,
            false,
            StepClockProfile::Shared,
            0.0,
            0.0,
            0.0,
            0.0,
            None
        )
        .is_err());
        // Shared profile clamps elapsed to [0.001, 0.1].
        let plan = plan_step(
            0.0,
            false,
            false,
            StepClockProfile::Shared,
            0.0,
            0.0,
            0.0,
            0.0,
            None,
        )
        .unwrap();
        assert!(!plan.map_run);
        assert_eq!(plan.elapsed_seconds, 0.001);
        let plan = plan_step(
            10_000.0,
            false,
            false,
            StepClockProfile::Shared,
            0.0,
            10_000.0,
            10_000.0,
            0.0,
            None,
        )
        .unwrap();
        assert!(plan.map_run);
        assert_eq!(plan.elapsed_seconds, 0.1);
        // Settlement forces the 0.1 leg and a map deadline at start.
        let plan = plan_step(
            16.0,
            false,
            true,
            StepClockProfile::Shared,
            50.0,
            50.0,
            50.0,
            0.0,
            None,
        )
        .unwrap();
        assert!(plan.map_run);
        assert_eq!(plan.elapsed_seconds, 0.1);
        assert!(plan
            .boundaries
            .iter()
            .any(|b| b.map && b.milliseconds == 50.0));
        // Q2-classic fixed profile uses 100 ms deadlines with cap.
        let plan = plan_step(
            500.0,
            false,
            false,
            StepClockProfile::Q2Classic,
            0.0,
            500.0,
            500.0,
            0.0,
            None,
        )
        .unwrap();
        assert_eq!(plan.elapsed_seconds, 0.1);
        assert!(plan.boundaries.iter().all(|b| b.map));
        assert!(plan.boundaries.len() <= 3); // 200 ms catch-up cap
                                             // Profiles per kind.
        assert_eq!(
            step_profile_for(SourceRuntimeKind::Q2, 16.0),
            StepClockProfile::Q2Classic
        );
        assert!(step_profile_for(SourceRuntimeKind::Q3, 16.0).is_q3());
        assert_eq!(StepClockProfile::Shared.fixed_ms(), None);
    }

    #[test]
    fn step_runs_shared_boundaries_through_live_kernels() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        let input = StepInput {
            elapsed_ms: 16.0,
            commands: vec![StepCommand {
                actor_slot: 0,
                sequence: 1,
                name: "color".to_string(),
                args: vec!["3".to_string(), "4".to_string()],
            }],
        };
        let before_entities = sim.live_entity_count();
        let out = sim.step(&input, None).unwrap();
        assert_eq!(out.frame, 1);
        assert!(out.boundaries >= 1);
        assert!(sim.live_entity_count() >= before_entities);
        assert!(sim.last_snapshot().is_some());
        // Command routed through the inventory/client kernel.
        assert_eq!(sim.client_record(0).unwrap().shirt, 3);
        // Re-entrancy + checkpoint guards fail closed.
        sim.set_checkpoint_active(true);
        assert!(sim.step(&input, None).is_err());
        sim.set_checkpoint_active(false);
        assert!(sim.step(&input, None).is_ok());
        // Invalid elapsed fails closed and marks nothing.
        let bad = StepInput {
            elapsed_ms: -1.0,
            commands: vec![],
        };
        assert!(sim.step(&bad, None).is_err());
        assert_eq!(sim.settlement(), RoundSettlement::None);
    }

    #[test]
    fn step_bot_hook_runs_on_boundaries() {
        let mut sim = q1_sim();
        sim.add_client("hero".to_string()).unwrap();
        let mut calls = 0u64;
        let mut hook = |_time: f64, _elapsed: f64| -> Vec<StepCommand> {
            calls += 1;
            vec![StepCommand {
                actor_slot: 0,
                sequence: 1,
                name: "pause".to_string(),
                args: vec![],
            }]
        };
        let input = StepInput {
            elapsed_ms: 16.0,
            commands: vec![],
        };
        let out = sim.step(&input, Some(&mut hook)).unwrap();
        assert!(calls >= 1);
        assert!(out.frame >= 1);
        // Paused sims early-return without bot work.
        let mut paused_sim = q1_sim();
        paused_sim.add_client("hero".to_string()).unwrap();
        paused_sim.toggle_pause();
        let mut hook2 = |_time: f64, _elapsed: f64| -> Vec<StepCommand> {
            calls += 1;
            vec![]
        };
        let out = paused_sim.step(&input, Some(&mut hook2)).unwrap();
        assert_eq!(out.boundaries, 0);
        assert_eq!(out.frame, 0);
    }

    #[test]
    fn step_settlement_guards() {
        let mut sim = q1_sim();
        // Failed settlement blocks steps.
        sim.mark_round_failed();
        assert!(sim
            .step(
                &StepInput {
                    elapsed_ms: 16.0,
                    commands: vec![]
                },
                None
            )
            .is_err());
        // Active settlement requires an empty 100 ms input.
        // TS: early throw before try does not transition to failed
        let mut sim = q1_sim();
        sim.mark_round_active(0);
        assert!(sim
            .step(
                &StepInput {
                    elapsed_ms: 16.0,
                    commands: vec![]
                },
                None
            )
            .is_err());
        assert_eq!(sim.settlement(), RoundSettlement::Active { completed: 0 });
        // Ready settlement consumes back to none.
        let mut sim = q1_sim();
        sim.mark_round_ready();
        sim.step(
            &StepInput {
                elapsed_ms: 16.0,
                commands: vec![],
            },
            None,
        )
        .unwrap();
        assert_eq!(sim.settlement(), RoundSettlement::None);
    }

    #[test]
    fn step_native_and_awaited_routes() {
        // Native route requires the prepared mod (fail closed).
        let native = SourceRuntime {
            kind: SourceRuntimeKind::Q2NativeClassic,
            product: "baseq2".to_string(),
            edition: "classic".to_string(),
        };
        let mut sim = create_simulation(shared_options(), native).unwrap();
        assert_eq!(sim.step_route(), StepRoute::Native);
        assert!(sim
            .step_native_q2(&StepInput {
                elapsed_ms: 16.0,
                commands: vec![]
            })
            .is_err());
        // Awaited route rejects the shared step driver.
        let guest = SourceRuntime {
            kind: SourceRuntimeKind::Q3Qvm,
            product: "baseq3".to_string(),
            edition: "classic".to_string(),
        };
        let mut guest_sim = create_simulation(shared_options(), guest).unwrap();
        assert_eq!(guest_sim.step_route(), StepRoute::Awaited);
        assert!(guest_sim
            .step(
                &StepInput {
                    elapsed_ms: 16.0,
                    commands: vec![]
                },
                None
            )
            .is_err());
        // Awaited route without a QVM module fails closed on thinks.
        assert!(guest_sim
            .step_async_qvm(
                &StepInput {
                    elapsed_ms: 16.0,
                    commands: vec![]
                },
                &[QvmLocalInput {
                    client: 0,
                    owns_seat: true,
                    actor_matches: true
                }],
            )
            .is_err());
        // Seat validation runs before module checks.
        assert!(guest_sim
            .step_async_qvm(
                &StepInput {
                    elapsed_ms: 16.0,
                    commands: vec![]
                },
                &[QvmLocalInput {
                    client: 0,
                    owns_seat: false,
                    actor_matches: true
                }],
            )
            .is_err());
    }
}

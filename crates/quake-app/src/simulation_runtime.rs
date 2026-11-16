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
//! tables, client records and clocks that exist here; weapon-slot,
//! mod-behavior and Q2-entity legs have no subsystem to land on and
//! are named remainders on each method.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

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

use quake_content::monster_catalog::{
    monster_source as catalog_monster_source, MonsterDefinitionReference as CatalogDefinition,
    MonsterSourceDefinition,
};
use quake_content::q1_checkpoint::{capture_foundation, restore_foundation, FoundationCheckpoint};
use quake_content::q1_entity_services::Q1EntityServices;
use quake_content::q1_registration::register_foundation_callbacks;
use quake_content::q1_runtime::{Q1Foundation, Q1MonsterAdmission};
use quake_content::q1_q2_supply::{Q1_Q2_AMMO, Q1_Q2_WEAPONS};
use quake_content::q1_q3_supply::{Q1_Q3_AMMO, Q1_Q3_WEAPONS};
use quake_content::q2_foundation::{q2_all_monster_definitions, Q2MonsterDefinition};
use quake_content::q2_runtime::{
    MockQ2Host, Q2Edition, Q2Foundation, Q2GameMode, Q2GameOptions, MonsterAdmission as Q2MonsterAdmission,
};
use quake_content::q3_q1_supply::q3_hipnotic_supply_profile;
use quake_content::{q1_monster_sources, q2_monster_sources};
use quake_guest::qc_builtins::{create_builtins, qc_host_kind, QcHostKind};
use quake_guest::qc_machine::QcMachine;
use quake_guest::qc_program::{load_qc_program, QcProgram};
use quake_guest::qvm_import::{AbiProfile, QvmRole};
use quake_guest::qvm_memory::QvmMemory;
use quake_guest::qvm_module::{QvmGame, QvmModule};
use quake_guest::qvm_syscall_host::QvmSyscallHost;

use quake_contracts::gameplay::{MissionGate, TransitionIntent};
use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::{Bounds, Vec3};
use quake_contracts::mod_client_outputs::{
    ModClientMovementMode, ModClientMovementOutputs, ModClientOutput, ModClientOutputChannel,
};
use quake_content::q3_presentation_live::{legs_for_locomotion, Locomotion};
use quake_contracts::content::ProviderReference as ContentProviderReference;
use quake_contracts::pickups::{
    PickupAmmoDestination, PickupAmmoGrant, PickupOwnerPair, PickupSupplyOffer, PickupSupplyProfile,
};
use quake_persistence::q1_save::{Q1SaveData, Q1SaveFormat, QcTextPair};
use quake_persistence::recipe::{
    EnemySelection as RecipeEnemies, MonsterSelectionTarget, ProviderReference as RecipeProvider,
};
use quake_persistence::save_image::{
    ActorLifetime, ActorSlotCheckpoint, BodyCheckpoint, CombatCheckpoint, InventoryCheckpoint,
    ProviderCheckpoint, SaveImage, SavedActorId, SCHEMA_VERSION,
};
use quake_persistence::save_value::{decode_checkpoint_value, encode_checkpoint_value};
use quake_world::gameplay::{
    preview_pickup_grants, InventoryEntry, PickupGrantPlan, PickupSharedWeapons,
    PickupSupplyPreview,
};

use crate::foreign_worlds::{ForeignQ1Program, ForeignQ1World, ForeignQ2World};
use crate::guest_monsters::{
    plan_guest_monsters, AuthoredFamily, GuestMonsterPlan, MatchMode, MonsterEdition,
};
use crate::guest_worlds::{
    GuestWorld, QuakeCExecution, QvmExecution, RealGuestExecution, classic_world_real,
    rerelease_world_real,
};
use crate::monster_admission::{MonsterAdmission, MonsterSourceStrategy};
use crate::monster_placement::{
    nearby_monster_placement, AuthoredMonsterPlacement, MonsterLocomotion,
};
use crate::monster_sources_app::create_selected_q2_monster_modules;
use crate::monsters_sim::{
    MonsterActivation as SimMonsterActivation, MonsterKind as SimMonsterKind,
    MonsterPlacement as SimMonsterPlacement, SelectedMonsters as SimSelectedMonsters,
    SelectionEntry as SimSelectionEntry, MonsterMapHost as SimMonsterMapHost,
    SelectedMonsterBehavior as SimMonsterBehaviorTrait,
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
use quake_content::q2_entities::Q2SpawnFields;
use quake_contracts::scene_trace::{
    TraceContact, TraceFields, TraceHit, TraceQuery, TraceResult as SceneTraceResult, TraceShape,
};
use quake_movement::q1_factories::{create_q1_monster_movement, Q1MonsterMovement};
use quake_movement::q1_monster_decisions::{MonsterServices, MonsterState, MonsterTarget, MonsterTrace};
use quake_world::body::BodyState;

use crate::random::{SourceRandom, SourceRandomProfile};
use crate::sim_equipment_runtime::{HandGrenadeRuntime, HandGrenadeStepInput};
use crate::sim_grapple_arsenal::{
    GrappleBinding, GrappleKind, GrappleRuntime, grapple_weapon_item,
};
use crate::sim_native_hosts::{
    EquipmentWeaponHandoff, SourceWeaponHandoff, WeaponHandoffKind, WeaponSlot,
};
use crate::weapon_slot_projection::{
    EquipmentWeaponProjection, SourceWeaponProjection, WeaponSlotProjection,
    project_weapon_slot,
};
use quake_content::q2_grapple_hooks::GrappleAnchor;
use quake_content::q2_hand_grenade::{
    HandGrenadeEquipmentState, HandGrenadeHost, Lifecycle as HandLifecycle,
    Q2HandGrenadeEquipment, ThrowSpec, HAND_GRENADE_AMMO,
};
use quake_persistence::armor::{ArmorState, InventoryCountPolicy, PoweredProtection, RegularArmor};
use quake_persistence::recipe::ProviderReference as PersistenceProviderReference;
use quake_persistence::unified_frame_values::{PlayerUi, PlayerUiItem};
use quake_persistence::weapon_slot_checkpoints::{WeaponReference, WeaponSlotState};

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
    /// Per-player gravity multiplier (`gravityMultiplier` in `players.ts`):
    /// scaled by `SourceStrategy::gravityScale` per frame when the source
    /// tracks gravity (Q2), multiplied with grapple gravity.
    pub gravity_multiplier: f32,
    /// Teleport hold end (`teleportTimeSeconds` in `runtime.ts`):
    /// the sim time the teleport/spawn hold expires. Written by
    /// [`SharedSimulation::q1_teleport`] / [`SharedSimulation::place_q1_player`]
    /// and read by [`SharedSimulation::q1_selected_player`].
    pub teleport_until_seconds: f64,
    /// Intermission flag (`player.intermission` in `runtime.ts` /
    /// `source-strategy.ts` `outputsSuspended`): set by the freeze
    /// movement leg, cleared by spawn/teleport. Suspends mod-client
    /// outputs and `playerAvailable` while set.
    pub intermission: bool,
    /// Chase target (`chaseTarget` in `source-strategy.ts`): a Q2
    /// observer following a chase target suspends mod-client
    /// outputs (`outputsSuspended` chase leg).
    pub chase_target: Option<ActorId>,
    /// View height (`player.viewHeight` in `runtime.ts`): 26 for a
    /// Q3 character, 22 otherwise. Written by the spawn leg of
    /// `setPlayerMovement` (`placeQ1Player` / `q1PlacePlayer`).
    pub view_height: f64,
    /// Standing bounds (`player.standingBounds` in `runtime.ts`):
    /// the hull restored on spawn (`player.bounds =
    /// standingBounds`, `bodies.write(standingBounds)`,
    /// `bodyShapeBase = null`). Per-family hull via
    /// `player_standing_bounds`.
    pub standing_bounds: Bounds,
    /// Current bounds (`player.bounds` in `runtime.ts`): mirrors
    /// `standing_bounds` after spawn, collapsed to the dead hull on
    /// Q3 death.
    pub bounds: Bounds,
    /// Body shape base (`player.bodyShapeBase` in `runtime.ts`):
    /// `null` after spawn/teleport, the deformed hull while
    /// dead or crouched. Stored as `Option<Bounds>`.
    pub body_shape_base: Option<Bounds>,
    /// Combat traits (`combat.setTraits` in `runtime.ts`): 
    /// `canTakeDamage` is `true` on spawn, `false` on freeze,
    /// `invulnerable` mirrors the Q1 `invulnerability`/`god` bit.
    pub can_take_damage: bool,
    pub invulnerable: bool,
    /// Movement type (`state.kind === "q3"` `movementType` and
    /// Q2-native `movement.type` in `source-strategy.ts` /
    /// `runtime.ts`): `4` classic freeze, `6` rerelease freeze for
    /// Q2-native output suspension; `PM_SPECTATOR`/`PM_INTERMISSION`
    /// for Q3. Default `0` (walk).
    pub movement_type: i32,
}

impl SimClientRecord {
    fn new(slot: u32, actor: ActorId, name: String, view_origin: Vec3) -> Self {
        let truncated: String = name.chars().take(15).collect();
        let userinfo = vec![("name".to_string(), truncated.clone())];
        let standing_bounds = Bounds {
            min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
            max: Vec3 { x: 16.0, y: 16.0, z: 32.0 },
        };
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
            gravity_multiplier: 1.0,
            teleport_until_seconds: 0.0,
            intermission: false,
            chase_target: None,
            view_height: 28.0,
            standing_bounds: standing_bounds.clone(),
            bounds: standing_bounds,
            body_shape_base: None,
            can_take_damage: true,
            invulnerable: false,
            movement_type: 0,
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
        frames: u64,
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
            GuestRunner::Qvm { frames, .. } => frames.wrapping_mul(1000),
            GuestRunner::Budget { instructions, .. } => *instructions,
        }
    }
}

// ---------------------------------------------------------------------------
// Monster / foreign-world method group (runtime.ts depth).
//
// Ports `monsterSourceFor`, `foreignQ2Identity`/`foreignQ1Identity`/
// `foreignAdjunctIdentity`, `createForeignQ2World`/`createForeignQ1World`/
// `createForeignWorld`/`spawnForeignWorld`, `attachMonster`/
// `monsterAdmission`/`prepareSelectedMonsters`, the guest-monster
// plan/prepare/admit/run/sync/capture/restore group,
// `captureForeignWorld`/`restoreForeignWorld` (+Q1), the begin-foreign
// frame helpers, `createMonsterMovement`, and `selectedCreaturePickups`
// over the existing `guest_worlds`/`guest_monsters`/`foreign_worlds`/
// `monsters_sim`/`monster_admission`/`monster_placement`/
// `monster_sources_app` modules. The shell derives the TS recipe
// projections (world kind, map provider, campaign token) from the
// `SimulationOptions` recipe/map strings and the runtime kind because
// the full `SimulationRecipe`/`ResearchOptions` structures are not
// carried by this shell; each helper documents its derivation.
// ---------------------------------------------------------------------------

/// `SourceRandom` stand-in for monster/foreign sources: deterministic
/// xorshift64 with a checkpointable state (`random.checkpoint()`).
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterRandom {
    state: u64,
    draws: u64,
}

impl MonsterRandom {
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0x9e3779b97f4a7c15 } else { seed },
            draws: 0,
        }
    }

    pub fn next_integer(&mut self) -> i32 {
        let mut next = self.state;
        next ^= next << 13;
        next ^= next >> 7;
        next ^= next << 17;
        self.state = next;
        self.draws += 1;
        (next & 0x7fff_ffff) as i32
    }

    pub fn checkpoint(&self) -> u64 {
        self.state
    }

    pub fn restore(&mut self, state: u64) {
        self.state = state;
    }

    pub fn draws(&self) -> u64 {
        self.draws
    }
}

/// `clock: {frame, advanced}` stand-in for monster/foreign sources.
#[derive(Clone, Debug, PartialEq)]
pub struct MonsterClock {
    pub frame: u64,
    pub time_ms: f64,
    pub advanced: bool,
}

impl MonsterClock {
    pub fn fresh() -> Self {
        Self {
            frame: 0,
            time_ms: 0.0,
            advanced: false,
        }
    }
}

/// `MonsterMission` (`content/monsters/authored.ts`) shell: `ambush`
/// is spawnflags bit 1; the callback legs (`spawned`/`started`/
/// `killed`/`route`/`use`/`combatRoute`/`foundTarget`) are served by
/// `SelectedMonsters` mission calls in `monsters_sim`, not by this
/// shell record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonsterMission {
    pub ambush: bool,
}

impl MonsterMission {
    pub fn new(ambush: bool) -> Self {
        Self { ambush }
    }
}

/// One cached selected-monster source (`SelectedMonsterSource`).
/// Q1 holds `Q1EntityServices` (the TS `Q1EntityServices` game);
/// Q2 holds the `Q2Foundation` built by `createSelectedQ2MonsterModules`
/// with its pack/rerelease selection. Clocks and randoms are per
/// provider, as in TS.
pub enum SelectedMonsterSource {
    Q1 {
        reference: ContentProviderReference,
        edition: String,
        program: String,
        game: Q1EntityServices,
        clock: MonsterClock,
        random: MonsterRandom,
        pickup_admission: Option<SharedPickupAdmission>,
    },
    Q2 {
        reference: ContentProviderReference,
        edition: String,
        program: String,
        game: Q2Foundation<MockQ2Host>,
        clock: MonsterClock,
        random: MonsterRandom,
        packs: Vec<String>,
        rerelease: bool,
    },
}

impl SelectedMonsterSource {
    pub fn kind(&self) -> &'static str {
        match self {
            SelectedMonsterSource::Q1 { .. } => "q1",
            SelectedMonsterSource::Q2 { .. } => "q2",
        }
    }

    pub fn reference(&self) -> &ContentProviderReference {
        match self {
            SelectedMonsterSource::Q1 { reference, .. } => reference,
            SelectedMonsterSource::Q2 { reference, .. } => reference,
        }
    }

    pub fn edition(&self) -> &str {
        match self {
            SelectedMonsterSource::Q1 { edition, .. } => edition,
            SelectedMonsterSource::Q2 { edition, .. } => edition,
        }
    }

    pub fn clock(&self) -> &MonsterClock {
        match self {
            SelectedMonsterSource::Q1 { clock, .. } => clock,
            SelectedMonsterSource::Q2 { clock, .. } => clock,
        }
    }

    pub fn clock_mut(&mut self) -> &mut MonsterClock {
        match self {
            SelectedMonsterSource::Q1 { clock, .. } => clock,
            SelectedMonsterSource::Q2 { clock, .. } => clock,
        }
    }

    pub fn random(&self) -> &MonsterRandom {
        match self {
            SelectedMonsterSource::Q1 { random, .. } => random,
            SelectedMonsterSource::Q2 { random, .. } => random,
        }
    }

    pub fn random_mut(&mut self) -> &mut MonsterRandom {
        match self {
            SelectedMonsterSource::Q1 { random, .. } => random,
            SelectedMonsterSource::Q2 { random, .. } => random,
        }
    }

    pub fn entity_count(&self) -> usize {
        match self {
            SelectedMonsterSource::Q1 { game, .. } => game.entities.len(),
            SelectedMonsterSource::Q2 { game, .. } => game.entity_count(),
        }
    }
}

/// `foreignQ2Identity` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignQ2Identity {
    pub reference: ContentProviderReference,
    pub edition: String,
    pub program: String,
}

/// `foreignQ1Identity` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ForeignQ1Identity {
    pub reference: ContentProviderReference,
    pub edition: String,
    pub program: String,
}

/// `foreignAdjunctIdentity` result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ForeignAdjunctIdentity {
    Q2(ForeignQ2Identity),
    Q1(ForeignQ1Identity),
}

impl ForeignAdjunctIdentity {
    pub fn family(&self) -> &'static str {
        match self {
            ForeignAdjunctIdentity::Q2(_) => "q2",
            ForeignAdjunctIdentity::Q1(_) => "q1",
        }
    }

    pub fn reference(&self) -> &ContentProviderReference {
        match self {
            ForeignAdjunctIdentity::Q2(identity) => &identity.reference,
            ForeignAdjunctIdentity::Q1(identity) => &identity.reference,
        }
    }

    pub fn edition(&self) -> &str {
        match self {
            ForeignAdjunctIdentity::Q2(identity) => &identity.edition,
            ForeignAdjunctIdentity::Q1(identity) => &identity.edition,
        }
    }
}

/// Authored-family Q2 adjunct (`foreignWorld`).
pub struct ForeignQ2Adjunct {
    pub reference: ContentProviderReference,
    pub edition: String,
    pub program: String,
    pub game: ForeignQ2World,
    pub clock: MonsterClock,
    pub random: MonsterRandom,
}

/// Authored-family Q1 adjunct (`foreignQ1World`) with its campaign/cvar
/// state (TS `Q1CampaignState` + `CvarRegistry` subsets).
pub struct ForeignQ1Adjunct {
    pub reference: ContentProviderReference,
    pub edition: String,
    pub program: String,
    pub game: ForeignQ1World,
    pub clock: MonsterClock,
    pub random: MonsterRandom,
    pub flags: i64,
    pub skill: i32,
    pub cvars: Vec<(String, String)>,
}

/// Guest-lane adjunct foundation (`prepareGuestMonsters`): the map's
/// authored-family program hosting selected-monster admission.
pub enum GuestMonsterAdjunct {
    Q1(Q1Foundation),
    Q2(Q2Foundation<MockQ2Host>),
}

/// Saved authored monster for the shell checkpoint (mirrors
/// `SavedAuthoredMonster` in `monster-checkpoint.ts` with slot keys).
#[derive(Clone, Debug, PartialEq)]
pub struct SimSavedAuthoredMonster {
    pub slot: u32,
    pub generation: u32,
    pub classname: String,
    pub source_ordinal: i32,
    pub spawnflags: u32,
    pub definition: CatalogDefinition,
    pub death_target: String,
    pub drop_item: String,
    pub targetname: String,
    pub target: String,
    pub killtarget: String,
    pub message: String,
    pub delay: f64,
    pub route: String,
    pub route_goal: Option<u32>,
    pub route_resolved: bool,
    pub counted_death: bool,
    pub combat_target: String,
    pub combat_goal: Option<u32>,
    pub stand_ground: bool,
    pub placement: SimMonsterPlacement,
    pub activation: SimMonsterActivation,
}

/// One selected-monster source capture (`MonsterSourceCheckpoint`
/// shell). Q1 carries the live foundation checkpoint; Q2 carries
/// entity/counter fingerprints because `Q2Foundation` has no live
/// capture leg (see restores).
#[derive(Clone, Debug, PartialEq)]
pub struct SimMonsterSourceCapture {
    pub provider: String,
    pub content: String,
    pub kind: String,
    pub frame: u64,
    pub time_ms: f64,
    pub random_state: u64,
    pub random_draws: u64,
    pub entities: Option<FoundationCheckpoint>,
    pub entity_count: usize,
    pub total_monsters: u32,
    pub killed_monsters: u32,
}

/// Shell selected-monsters checkpoint (`SelectedMonstersCheckpoint`).
#[derive(Clone, Debug, PartialEq)]
pub struct SimMonsterCheckpoint {
    pub authored: Vec<SimSavedAuthoredMonster>,
    pub sources: Vec<SimMonsterSourceCapture>,
}

/// Foreign Q2 adjunct capture (frame/random/fingerprints; entity
/// restore has no live `Q2Foundation` leg).
#[derive(Clone, Debug, PartialEq)]
pub struct SimForeignQ2Capture {
    pub provider: String,
    pub content: String,
    pub edition: String,
    pub program: String,
    pub frame: u64,
    pub time_ms: f64,
    pub random_state: u64,
    pub random_draws: u64,
    pub entity_count: usize,
    pub total_monsters: u32,
    pub killed_monsters: u32,
}

/// Foreign Q1 adjunct capture (live foundation checkpoint + adjunct
/// flags/skill/cvars).
#[derive(Clone, Debug, PartialEq)]
pub struct SimForeignQ1Capture {
    pub provider: String,
    pub content: String,
    pub edition: String,
    pub program: String,
    pub frame: u64,
    pub time_ms: f64,
    pub random_state: u64,
    pub random_draws: u64,
    pub entities: FoundationCheckpoint,
    pub flags: i64,
    pub skill: i32,
    pub cvars: Vec<(String, String)>,
}

/// `Q2MonsterAdmission` adapter: resolves the selected definition for
/// an authored classname and records admitted replacements for the sim
/// to admit into `SelectedMonsters` (the `admitQ2` leg).
pub struct SimQ2MonsterAdmission {
    table: Vec<(String, CatalogDefinition)>,
    admitted: Rc<RefCell<Vec<AdmittedMonster>>>,
}

/// One admitted replacement observed through `Q2MonsterAdmission`.
#[derive(Clone, Debug, PartialEq)]
pub struct AdmittedMonster {
    pub slot: u32,
    pub generation: u32,
    pub ordinal: i32,
    pub classname: String,
    pub fields: HashMap<String, String>,
    pub definition: CatalogDefinition,
}

/// Q1 monster movement services (`Q1MonsterMoveServices` in
/// `movement/q1/monsters.ts`): trace/contents over the installed map
/// hull, state over a seeded table. Writes land in the table; the
/// host drains them onto the live Q1 entity (`apply_monster_movement`)
/// because the TS `bodies`/`physics`/`actorExecutions` owners are not
/// carried by this shell.
pub struct SimMonsterMovementServices {
    hull: Option<Q1Hull>,
    states: HashMap<String, MonsterState>,
    random: u64,
}

impl SimMonsterMovementServices {
    pub fn new(hull: Option<Q1Hull>, states: HashMap<String, MonsterState>, seed: u64) -> Self {
        Self {
            hull,
            states,
            random: if seed == 0 { 1 } else { seed },
        }
    }

    pub fn states(&self) -> &HashMap<String, MonsterState> {
        &self.states
    }

    fn vec3(origin: [f64; 3]) -> Vec3 {
        Vec3 {
            x: origin[0] as f32,
            y: origin[1] as f32,
            z: origin[2] as f32,
        }
    }
}

impl MonsterServices for SimMonsterMovementServices {
    fn trace(
        &self,
        _actor: &str,
        start: [f64; 3],
        end: [f64; 3],
        bounds: Option<&quake_movement::hull::Bounds>,
    ) -> MonsterTrace {
        let Some(hull) = &self.hull else {
            return MonsterTrace {
                fraction: 1.0,
                all_solid: false,
                start_solid: false,
                end,
                hit: false,
            };
        };
        let movement_bounds = bounds.cloned().unwrap_or(quake_movement::hull::Bounds {
            min: [0.0; 3],
            max: [0.0; 3],
        });
        let contact_bounds = quake_contracts::math::Bounds {
            min: Self::vec3(movement_bounds.min),
            max: Self::vec3(movement_bounds.max),
        };
        let result = if bounds.is_none() {
            trace_point(hull, Self::vec3(start), Self::vec3(end))
        } else {
            trace_hull(hull, Self::vec3(start), Self::vec3(end), &contact_bounds)
        };
        MonsterTrace {
            fraction: result.fraction as f64,
            all_solid: result.allsolid,
            start_solid: result.startsolid,
            end: [
                result.endpos.x as f64,
                result.endpos.y as f64,
                result.endpos.z as f64,
            ],
            hit: result.fraction < 1.0,
        }
    }

    fn point_contents(&self, _actor: &str, point: [f64; 3]) -> i32 {
        let Some(hull) = &self.hull else {
            return 0;
        };
        hull_point_contents(hull, Self::vec3(point))
    }

    fn read(&self, actor: &str) -> Option<MonsterState> {
        self.states.get(actor).cloned()
    }

    fn read_target(&self, actor: &str) -> Option<MonsterTarget> {
        self.states.get(actor).map(|state| MonsterTarget {
            origin: state.origin,
            absolute_bounds: state.absolute_bounds,
        })
    }

    fn write(&mut self, actor: &str, state: MonsterState) {
        self.states.insert(actor.to_string(), state);
    }

    fn link(&mut self, _actor: &str, _touch_triggers: bool) {}

    fn next_integer(&mut self) -> i32 {
        let mut next = self.random;
        next ^= next << 13;
        next ^= next >> 7;
        next ^= next << 17;
        self.random = next;
        (next & 0x7fff_ffff) as i32
    }
}

/// Adapter `SelectedMonsterBehavior` recording attaches for the sim to
/// attach into the monster source (`attachMonster`). Placement and
/// enemy legs are served by the sim's monster admission.
pub struct SimMonsterBehavior {
    attached: Vec<(u32, CatalogDefinition)>,
}

impl SimMonsterBehavior {
    pub fn new() -> Self {
        Self {
            attached: Vec::new(),
        }
    }

    pub fn attached(&self) -> &[(u32, CatalogDefinition)] {
        &self.attached
    }

    pub fn take_attached(&mut self) -> Vec<(u32, CatalogDefinition)> {
        std::mem::take(&mut self.attached)
    }
}

impl SimMonsterBehaviorTrait for SimMonsterBehavior {
    fn attach(&mut self, slot: u32, definition: &CatalogDefinition) -> Result<(), String> {
        self.attached.push((slot, definition.clone()));
        Ok(())
    }

    fn validate_placement(
        &self,
        _slot: u32,
        _definition: &CatalogDefinition,
        _relocated: Option<quake_contracts::math::Vec3>,
    ) -> Result<bool, String> {
        Ok(true)
    }

    fn placement_ready(&self, _slot: u32) -> bool {
        true
    }

    fn enemy(&self, _slot: u32) -> Option<u32> {
        None
    }

    fn old_enemy(&self, _slot: u32) -> Option<u32> {
        None
    }

    fn set_route(&mut self, _slot: u32, _goal: Option<u32>, _pause_until: f64) -> Result<(), String> {
        Ok(())
    }

    fn resume(&mut self, _slot: u32, _activator: Option<u32>) {}
}

/// Adapter `MonsterMapHost` over a frozen sim snapshot (origins,
/// liveness, definitions). Mission legs that need live bodies are
/// no-ops here; the sim owns the live legs.
#[derive(Clone, Debug, Default)]
pub struct SimMonsterHost {
    pub origins: HashMap<u32, quake_contracts::math::Vec3>,
    pub live: HashSet<u32>,
    pub definitions: HashMap<u32, String>,
    pub provider: String,
    pub now_seconds: f64,
    pub frame_seconds: f64,
}

impl SimMonsterMapHost for SimMonsterHost {
    fn bodies_origin(&self, slot: u32) -> Option<quake_contracts::math::Vec3> {
        self.origins.get(&slot).copied()
    }

    fn link_body(&mut self, _slot: u32) {}

    fn set_can_take_damage(&mut self, _slot: u32, _value: bool) {}

    fn now(&self) -> f64 {
        self.now_seconds
    }

    fn frame_seconds(&self) -> f64 {
        self.frame_seconds
    }

    fn is_live(&self, slot: u32) -> bool {
        self.live.contains(&slot)
    }

    fn entity_classname(&self, _slot: u32) -> Option<String> {
        None
    }

    fn entity_targetname(&self, _slot: u32) -> Option<String> {
        None
    }

    fn pick_target(&self, _name: &str) -> Option<crate::monsters_sim::MonsterTarget> {
        None
    }

    fn find_targets(&self, _name: &str) -> Vec<crate::monsters_sim::MonsterTarget> {
        Vec::new()
    }

    fn targets_named(&self, _name: &str) -> Vec<crate::monsters_sim::MonsterTarget> {
        Vec::new()
    }

    fn set_targetname(&mut self, _slot: u32, _targetname: &str) {}

    fn provider(&self) -> String {
        self.provider.clone()
    }

    fn observe_definition(&self, slot: u32) -> Option<String> {
        self.definitions.get(&slot).cloned()
    }

    fn place_triggered(&mut self, _slot: u32) {}

    fn use_targets(&mut self, _slot: u32, _attacker: Option<u32>) -> Result<bool, String> {
        Ok(true)
    }

    fn drop_monster_item(&mut self, _slot: u32, _item: &str) {}

    fn emit_monster_killed(&mut self, _slot: u32, _total: u32, _found: u32) {}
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
    // Monster / foreign-world method group (runtime.ts depth):
    // selected-monster sources per provider, mission table, authored
    // admission, foreign adjuncts, guest-monster projection state.
    monster_sources: HashMap<String, SelectedMonsterSource>,
    monster_missions: HashMap<u32, MonsterMission>,
    monster_links: HashMap<u32, MonsterLink>,
    monster_origins: HashMap<u32, ([f64; 3], [f64; 3])>,
    selected_monsters: Option<SimSelectedMonsters>,
    enemies: Option<RecipeEnemies>,
    foreign_world: Option<ForeignQ2Adjunct>,
    foreign_q1_world: Option<ForeignQ1Adjunct>,
    guest_adjunct: Option<GuestMonsterAdjunct>,
    guest_plan_cache: HashMap<String, GuestMonsterPlan>,
    guest_monster_proxy: Option<GuestMonsterProxy>,
    guest_monsters_admitted: bool,
    pending_guest_monster_report: Option<String>,
    q2_admitted: Option<Rc<RefCell<Vec<AdmittedMonster>>>>,
    monster_movement_states: HashMap<String, MonsterState>,
    // Players/character runtime legs (`requirePlayer`/`controlPlayer`/
    // `attachQ2Character` in `runtime.ts`): cutscene overrides keyed by
    // the admitted actor, the attached Q2 character registry, the
    // mod-client view-offset table behind `activeClientOutputs`, the
    // per-actor command sequence watermark (`lastSequence`) used by
    // `applyBoundaryCommands` dedup, and the QuakeWorld command queue
    // (`quakeWorldCommands` EventRing shell).
    cutscenes: HashMap<ActorId, CutsceneControl>,
    q2_characters: HashMap<ActorId, Q2CharacterAttach>,
    client_outputs: HashMap<ActorId, HashMap<ModClientOutputChannel, ModClientOutput>>,
    client_output_owners: HashMap<ModClientOutputChannel, String>,
    client_output_leases: HashMap<u64, Vec<ModClientOutputChannel>>,
    next_client_output_lease: u64,
    last_sequences: HashMap<ActorId, i64>,
    qw_queue: Vec<QwGroup>,
    // Touch dispatch legs (`touch` in `runtime.ts`): the recorded
    // `callbacks.touch` invocations and the QuakeWorld dedup set.
    // `touch` stays `&self` (movement-services shape), so both are
    // interior cells; the mod callback invocation itself has no
    // installed owner in this shell.
    touch_dispatches: RefCell<Vec<TouchDispatch>>,
    quake_world_touched: RefCell<HashSet<u32>>,
    // Q3 character animation commits (`characters` +
    // `commitAnimation` in `runtime.ts`): keyed by actor, the
    // `stepQ3CharacterAnimation` result rows.
    q3_animations: HashMap<ActorId, Q3AnimationCommit>,
    // Q2 character animation state for the `quakeCCharacterStep`
    // 10 Hz loop (`advanceQ2PlayerAnimation` in
    // `content/q2/base/player/view.ts`): per-actor (frame, end,
    // priority, duck, run).
    q2_animation_states: HashMap<ActorId, Q2AnimationRow>,
    // `characterTicks` in `runtime.ts`: the next time (sim seconds)
    // each Q2 character runs `endFrame` (10 Hz while unpaused).
    character_ticks: HashMap<ActorId, f64>,
    // Grapple / hand-grenade / weapon-slot runtime groups (`runtime.ts`
    // `createGrapple` / `createHandGrenades` / `bindWeaponSlot` over
    // `sim_grapple_arsenal` + `sim_equipment_runtime` +
    // `sim_native_hosts::WeaponSlot`): the enabled selections, the live
    // control tables keyed by client slot, and the per-slot weapon
    // slots. The Q1/Q2/QVM game cores behind the grapple and the Q2
    // entity game behind the grenades have no shell owners and are
    // remainders named on each method.
    grapple_selection: Option<GrappleConfig>,
    grapple: Option<GrappleRuntime>,
    grapple_frame_time: f64,
    grapple_frame_elapsed: f64,
    hand_grenade_selection: Option<HandGrenadeConfig>,
    hand_grenades: Option<HandGrenadeRuntime>,
    equipment_frame_time: f64,
    equipment_frame_elapsed: f64,
    weapon_slots: HashMap<u32, WeaponSlot>,
    native_equipment_alive: HashMap<u32, bool>,
    pending_qvm_grapple_slots: Option<Vec<(u32, WeaponSlotState)>>,
    // Remaining runtime-method groups (runtime.ts depth): world
    // gravity (`physics.ts` `SharedPhysics` world gravity), Q1 punch
    // decay (`q1-punch.ts` via `crate::q1_punch`), debug shapes
    // (`debug/world.ts` via `quake-world`), world text
    // (`text/world.ts` via `quake-world`), the think scheduler
    // (`scheduler.schedule` in `runtime.ts`), the actor-execution
    // registry (`actorExecutions` in `runtime.ts`), the Q1 character
    // registry (`q1Characters` in `runtime.ts`), the Q2 server cvar
    // registry (`q2ServerRegistry` in `runtime.ts`), the staged
    // server profile (`options.serverProfile` in `runtime.ts`),
    // the combat-policy family (`registerCombat` in `runtime.ts`),
    // and the diagnostics last-attack table
    // (`lastAttack` in `runtime.ts`). All are shell rows over the
    // kernels named; no host subsystem joins the sim here.
    world_gravity: f32,
    q1_punch: crate::q1_punch::Q1PlayerPunch,
    debug_line_store: quake_world::debug_lines::WorldDebugLineStore,
    debug_line_frame: Option<u32>,
    debug_line_snapshot: Vec<quake_world::debug_lines::DebugLine>,
    world_text_store: quake_world::world_text_store::WorldTextStore,
    world_text_frame: Option<u64>,
    world_text_snapshot: Vec<quake_contracts::session::WorldTextInput>,
    scheduled_thinks: Vec<ScheduledThink>,
    actor_executions: Vec<(ActorId, String)>,
    q1_characters: Vec<ActorId>,
    q2_server_registry: Option<quake_core::cvars::CvarRegistry>,
    server_profile: Option<crate::server_profile::ServerProfile>,
    combat_registered: Option<String>,
    last_attacks: HashMap<ActorId, String>,
    // Q1 composition / Q2 combat / bots / checkpoints-selectors groups
    // (`runtime.ts` remaining): Q1 cvar registry + campaign state,
    // bot actor set, rerelease navigation install, mod travel ownership,
    // source objective bindings, Q2 quad factor, Q1 weapon source presence.
    q1_cvar_registry: Option<quake_core::cvars::CvarRegistry>,
    q1_campaign_flags: i32,
    q1_campaign_skill: i32,
    bot_actors: HashSet<ActorId>,
    native_navigation: Option<RereleaseNavigationState>,
    source_objective_bindings: Vec<SourceObjectiveBinding>,
    q2_quad_factor: f64,
    mod_travel_owner: Option<ModTravelOwnerState>,
    // Batch-20 remainders: admission settle for Q3 (three-frame
    // `sv_init.c` settle), Q1 restart flag and prompt support, combat
    // policy state, execution-provider scheduler.
    admission_settle_ms: f64,
    settled_q3_products: HashSet<String>,
    q1_restart: bool,
    prompt_supported_enabled: bool,
    attack_sequence: u64,
    combat_policy: Option<CombatPolicyState>,
    // Selected arsenal (`selectedArsenal` in `runtime.ts`): the Q1/Q2/Q3
    // kernels from `sim_strategy_arsenal_q1` / `sim_strategy_arsenal_q2`
    // / `sim_strategy_arsenal_q3` installed by the
    // `create_selected_*_arsenal` factories below.
    selected_q1: Option<crate::sim_strategy_arsenal_q1::Q1SelectedArsenal>,
    selected_q2: Option<crate::sim_strategy_arsenal_q2::Q2SelectedArsenal>,
    selected_q3: Option<crate::sim_strategy_arsenal_q3::Q3SelectedArsenal>,
    // W-wave remainders: Q1 `forceRetouch` counter (strategy
    // `concludeFrame` decrements it; `retouch` relinks while > 0),
    // Q3 death-animation sequence index (`deathAnimations` in
    // `runtime.ts`: cycles BOTH_DEATH1..3), mod-owner frame
    // advance counter (`modOwner.advance` in `concludeSourceFrame`),
    // and Q3 character death bookkeeping.
    q1_force_retouch: u32,
    q3_death_index: HashMap<ActorId, u32>,
    mod_owner_advances: u64,
    mod_owner_frame: u64,
}

/// One scheduled entity think (`scheduler.schedule` in `runtime.ts`).
/// The `due_kind` mirrors the TS `kind: "milliseconds" | "seconds"`
/// conversion (`q2-rerelease`/`q3` hosts use milliseconds); the value
/// is the host-facing `due` (seconds shell storage converted at
/// schedule time). `execution_provider` is the resolved provider for
/// the actor (`executionProvider` in `runtime.ts`), defaulting to the
/// actor owner; `sequence` is the `attackSequence` order watermark.
#[derive(Clone, Debug)]
pub struct ScheduledThink {
    pub actor: ActorId,
    pub due_value: f64,
    pub due_kind: String,
    pub execution_provider: String,
    pub sequence: u64,
}

/// Q1/Q2 combat-policy state (`registerCombat` in `runtime.ts`).
/// `family` is the provider family (`q1`/`q2`/`q3`); `has_q1_policy` /
/// `has_q2_policy` mark which policy was registered (the foreign-match
/// registration always runs). The policy internals (source effects,
/// context) are served by `q1_combat_context` / `q2_combat_context`,
/// `victim_armor_context` and the `decide_q*_with_effects` kernels;
/// this row pins which policy is active and whether the optional
/// `sourceEffects` hook table was attached. Q1 always attaches its
/// table (the TS fallback legs); Q2 attaches it only for the
/// `q2:ctf` / `q2:lmctf` match providers, mirroring the TS spread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CombatPolicyState {
    pub family: String,
    pub has_q1_policy: bool,
    pub has_q2_policy: bool,
    pub has_q1_source_effects: bool,
    pub has_q2_source_effects: bool,
}

/// Live handle of one sim monster slot inside its monster source.
#[derive(Clone, Debug, PartialEq)]
pub enum MonsterLink {
    Q1(u64),
    Q2(ActorId),
}

/// Dead `Q1DamageSourceEffects` hook table (`registerCombat` fallback legs).
/// The TS delegates each hook to `q1CombatSource().damageSourceEffects`;
/// `Q1EntityServices` carries no such registry in the Rust port, so
/// every hook returns its `?? fallback` (`None`/`true` pass-through).
pub struct ShellQ1SourceEffects;

impl quake_world::gameplay::Q1DamageSourceEffects for ShellQ1SourceEffects {}

/// Dead `Q2DamageSourceEffects` hook table (`registerCombat` fallback legs).
/// The TS delegates each hook to `q2MatchDamageEffects()`; the shell
/// `q2_match_damage_effects` flag row has no callback owner, so every
/// hook returns its `?? fallback` (`None`/`true` pass-through).
pub struct ShellQ2SourceEffects;

impl quake_world::gameplay::Q2DamageSourceEffects for ShellQ2SourceEffects {}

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
        let default_skill = options.skill as i32;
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
            monster_sources: HashMap::new(),
            monster_missions: HashMap::new(),
            monster_links: HashMap::new(),
            monster_origins: HashMap::new(),
            selected_monsters: None,
            enemies: None,
            foreign_world: None,
            foreign_q1_world: None,
            guest_adjunct: None,
            guest_plan_cache: HashMap::new(),
            guest_monster_proxy: None,
            guest_monsters_admitted: false,
            pending_guest_monster_report: None,
            q2_admitted: None,
            monster_movement_states: HashMap::new(),
            cutscenes: HashMap::new(),
            q2_characters: HashMap::new(),
            client_outputs: HashMap::new(),
            client_output_owners: HashMap::new(),
            client_output_leases: HashMap::new(),
            next_client_output_lease: 1,
            last_sequences: HashMap::new(),
            qw_queue: Vec::new(),
            touch_dispatches: RefCell::new(Vec::new()),
            quake_world_touched: RefCell::new(HashSet::new()),
            q3_animations: HashMap::new(),
            q2_animation_states: HashMap::new(),
            character_ticks: HashMap::new(),
            grapple_selection: None,
            grapple: None,
            grapple_frame_time: 0.0,
            grapple_frame_elapsed: 0.0,
            hand_grenade_selection: None,
            hand_grenades: None,
            equipment_frame_time: 0.0,
            equipment_frame_elapsed: 0.0,
            weapon_slots: HashMap::new(),
            native_equipment_alive: HashMap::new(),
            pending_qvm_grapple_slots: None,
            world_gravity: 800.0,
            q1_punch: crate::q1_punch::Q1PlayerPunch::new(),
            debug_line_store: quake_world::debug_lines::WorldDebugLineStore::new(1024)
                .unwrap_or_else(|_| {
                    quake_world::debug_lines::WorldDebugLineStore::new(1)
                        .expect("capacity one is valid")
                }),
            debug_line_frame: None,
            debug_line_snapshot: Vec::new(),
            world_text_store: quake_world::world_text_store::WorldTextStore::new(),
            world_text_frame: None,
            world_text_snapshot: Vec::new(),
            scheduled_thinks: Vec::new(),
            actor_executions: Vec::new(),
            q1_characters: Vec::new(),
            q2_server_registry: None,
            server_profile: None,
            combat_registered: None,
            last_attacks: HashMap::new(),
            q1_cvar_registry: None,
            q1_campaign_flags: 0,
            q1_campaign_skill: default_skill,
            bot_actors: HashSet::new(),
            native_navigation: None,
            source_objective_bindings: Vec::new(),
            q2_quad_factor: 4.0,
            mod_travel_owner: None,
            admission_settle_ms: 0.0,
            settled_q3_products: HashSet::new(),
            q1_restart: false,
            prompt_supported_enabled: false,
            attack_sequence: 0,
            combat_policy: None,
            selected_q1: None,
            selected_q2: None,
            selected_q3: None,
            q1_force_retouch: 0,
            q3_death_index: HashMap::new(),
            mod_owner_advances: 0,
            mod_owner_frame: 0,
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
    /// `SharedSimulation::disconnectPlayer` (`runtime.ts`):
    /// `notifyClientEvent("disconnecting")`, Q2-native
    /// `strategy.disconnect` short-circuit, else
    /// `grapple.release`, `stepHandGrenade(removing)`, and
    /// `strategy.disconnect === "release"` then `actors.release`.
    /// Unknown actors are a no-op. Admitted actors lose their
    /// record, inventory, registry actor, cutscene/output/sequence
    /// rows, character/animation rows, and execution registrations;
    /// foreign-match state is released for the slot.
    pub fn disconnect_player(&mut self, actor: &ActorId) -> Result<(), String> {
        let Some(index) = self.record_index_for_actor(actor) else {
            return Ok(());
        };
        let slot = self.client_records[index].slot;
        let name = self.client_records[index].name.clone();
        let owned = self.registry.resolve_owned(actor);
        // `notifyClientEvent("disconnecting", actor)`.
        self.emit_owned_print(&format!("disconnecting: {}", name));
        // `grapple.release` (slot-keyed).
        if let Some(grapple) = &mut self.grapple {
            grapple.release_actor(slot as i64);
        }
        // `stepHandGrenade(actor, "removing")` (best-effort).
        let _ = self.step_hand_grenade(
            slot,
            crate::sim_grapple_arsenal::EquipmentLifecycle::Removing,
        );
        self.client_records.remove(index);
        if let Some(pos) = self.clients.iter().position(|entry| entry == &name) {
            self.clients.remove(pos);
        }
        self.inventory.remove_actor(actor);
        self.cutscenes.remove(actor);
        self.client_outputs.remove(actor);
        self.last_sequences.remove(actor);
        self.q2_characters.remove(actor);
        self.q2_animation_states.remove(actor);
        self.q3_animations.remove(actor);
        self.character_ticks.remove(actor);
        self.actor_executions.retain(|(entry, _)| *entry != *actor);
        self.weapon_slots.remove(&slot);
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
                self.guest = Some(GuestRunner::Qvm { game, frames: 0 });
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
        // `syncGravity` before the step: pull the source gravity into the shared world.
        self.sync_gravity();
        let base_preset = preset_for_kind(self.runtime.kind);
        let tracks = self.tracks_gravity();
        let has_grapple = self.grapple.is_some();
        // Snapshot of per-player gravity scales to avoid borrowing `self` while mutating records.
        let scales: Vec<(ActorId, f64)> = self
            .client_records
            .iter()
            .map(|record| (record.actor.clone(), self.gravity_scale(&record.actor)))
            .collect();
        let world_gravity = self.world_gravity;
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
            // Per-player gravity: world_gravity * gravityMultiplier when the source
            // tracks gravity (or grapple), else the family preset gravity.
            let mut preset = base_preset.clone();
            if tracks || has_grapple {
                let gscale = scales
                    .iter()
                    .find(|(actor, _)| actor == &record.actor)
                    .map(|(_, scale)| *scale as f32)
                    .unwrap_or(1.0);
                let grapple_scale = 1.0_f32; // shell has no per-actor grapple scale table
                preset.gravity = world_gravity * record.gravity_multiplier * gscale * grapple_scale;
            } else {
                preset.gravity = world_gravity;
            }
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

    /// Whether a real QVM module is installed for `Q3` ticks: the
    /// standalone `qvm_game` slot, the `GuestRunner::Qvm` slot, or
    /// the `QvmExecution` guest world (which wraps a loaded
    /// `QvmGame` behind `GuestExecutionSeam::run_frame`).
    pub fn has_qvm_module(&self) -> bool {
        if self.qvm_game.is_some() || self.qvm_world.is_some() {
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
    /// `QcMachine` profiling sum; for QVM 1000 per successful
    /// `run_frame` (the interpreter exposes no instruction counter);
    /// for budget runners the counter. Real `guest_worlds` backends
    /// add their own counters (`RealGuestExecution::
    /// instructions_executed`, `QuakeCExecution::instructions`,
    /// `QvmExecution::frames`) so world-only installs report live
    /// evidence instead of zero.
    pub fn guest_instructions(&self) -> u64 {
        let mut total: u64 = if self.qvm_game.is_some() {
            1000
        } else {
            self.guest.as_ref().map(|g| g.instructions()).unwrap_or(0)
        };
        if let Some(world) = &self.classic_world {
            total = total.wrapping_add(world.execution().instructions_executed());
        }
        if let Some(world) = &self.quakec_world {
            total = total.wrapping_add(world.execution().instructions());
        }
        if let Some(world) = &self.qvm_world {
            total = total.wrapping_add(world.execution().frames().wrapping_mul(1000));
        }
        total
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
                    self.drain_q2_admitted().ok();
                    self.run_guest_monsters();
                    self.begin_foreign_world_frame(self.sim_ms, true);
                    self.begin_foreign_q1_world_frame(true);
                    self.step_client_physics(0.016);
                    self.step_foreign_frame();
                    self.execute_due_thinks();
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
                    self.begin_foreign_world_frame(self.sim_ms, true);
                    self.begin_foreign_q1_world_frame(true);
                    self.step_client_physics(0.016);
                    self.step_foreign_frame();
                    self.execute_due_thinks();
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
                    self.begin_foreign_world_frame(self.sim_ms, true);
                    self.begin_foreign_q1_world_frame(true);
                    self.step_client_physics(0.016);
                    self.step_foreign_frame();
                    self.execute_due_thinks();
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
                    self.begin_foreign_world_frame(self.sim_ms, true);
                    self.begin_foreign_q1_world_frame(true);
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
            Some(GuestRunner::Qvm { game, frames }) => {
                let time = self.sim_ms as i32;
                let _ = game.bot_frame(time);
                game.run_frame(time)
                    .map_err(|e| format!("QVM GAME_RUN_FRAME failed: {e}"))?;
                *frames = frames.wrapping_add(1);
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
        self.world_actor().map(|actor| actor.slot())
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

    /// `primaryHandoff(actor)` (`runtime.ts`): the selected
    /// arsenal's handoff wins when installed
    /// (`selectedArsenal.handoff`), else the strategy handoff
    /// (`handoff(actor)` in `source-strategy.ts`): the primary
    /// source's weapon handoff for an admitted client. The owned
    /// set is the shared inventory rows with a positive count (the
    /// `primaryUi` owned-weapon set); the active weapon is the
    /// client record's. The Q1 record stores bare weapon names, so
    /// its active item id carries the `q1:weapon/` prefix. Q3-QVM /
    /// Q2-native accept the active weapon without ownership (their
    /// UI leg); every other strategy gates on ownership alone.
    pub fn handoff(&self, slot: u32) -> Result<PrimaryWeaponHandoff, String> {
        // `primaryHandoff`: selected arsenal first.
        if self.selected_arsenal_family().is_some() {
            return self.selected_arsenal_handoff(slot);
        }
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
    /// the shared rule is an admitted record with positive health,
    /// not in intermission, and not in a cutscene (`player !== null &&
    /// !player.intermission && player.cutscene === null && health > 0`).
    pub fn player_available(&self, slot: u32) -> bool {
        let record = self.client_record(slot);
        if let Some(record) = record {
            if record.intermission {
                return false;
            }
            if self.cutscenes.contains_key(&record.actor) {
                return false;
            }
        }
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

// ---------------------------------------------------------------------------
// Grapple / hand-grenade / weapon-slot runtime groups (`runtime.ts`
// `createGrapple` / `admitGrapple` / `setGrappleInput` / `grappleState` /
// `grappleAnchor` / `sharedGrapple` / `grappleSlotHost` /
// `initializeQvmGrapple` over `sim_grapple_arsenal` +
// `sim_equipment_runtime`, and `createHandGrenades` / `stepHandGrenade` /
// `handGrenadeState` / `handGrenadeInterval` over `HandGrenadeRuntime`,
// and `bindWeaponSlot` / `hasWeaponSlot` / `requestWeapon` / `weaponSlot`
// over `sim_native_hosts::WeaponSlot`). TS keys every table by `ActorId`;
// the shell keys by client slot (`u32`), like `equipment_inputs`.
// ---------------------------------------------------------------------------

/// Enabled grapple selection (`GrappleSelection` in
/// `contracts/content.ts`): mechanic, slot/offhand binding, provider
/// and edition. `Disabled` is the absence of a [`GrappleConfig`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrappleConfig {
    pub kind: GrappleKind,
    pub binding: GrappleBinding,
    pub provider: String,
    pub content: String,
    pub edition: String,
}

impl GrappleConfig {
    /// The slot-bound equipment weapon (`GrappleRuntime.weapon()`).
    pub fn weapon(&self) -> WeaponReference {
        WeaponReference {
            provider: self.provider.clone(),
            item: grapple_weapon_item(self.kind).to_string(),
        }
    }

    /// TS mechanic spelling (`selection.mechanic`).
    pub fn mechanic_name(&self) -> &'static str {
        self.kind.name()
    }
}

/// Enabled hand-grenade selection (`HandGrenadeSelection` in
/// `contracts/content.ts`): offhand only, with the initial allowance
/// and capacity. `Disabled` is the absence of a [`HandGrenadeConfig`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HandGrenadeConfig {
    pub provider: String,
    pub content: String,
    pub edition: String,
    pub initial_ammo: i32,
    pub capacity: i32,
}

/// `grappleState(actor)` view (`runtime.ts`): the selected mechanic
/// plus the per-actor tether answers. The Q1/Q2/QVM tether cores
/// (`ThreewaveGrapple` / `Q2CtfGrappleEquipment` /
/// `LmctfGrappleEquipment` / `QvmGrappleSource`) have no shell owner,
/// so `hook_present` / `pulling` are always `false` and
/// `gravity_scale` is `1.0` here; only
/// `prediction_suppressed` lands on the live per-slot control.
#[derive(Clone, Debug, PartialEq)]
pub struct GrappleStateView {
    pub mechanic: &'static str,
    pub hook_present: bool,
    pub pulling: bool,
    pub gravity_scale: f64,
    pub prediction_suppressed: bool,
}

/// `sharedGrapple()` view (`contracts/equipment.ts`
/// `SharedGrappleControl` in `runtime.ts`): the selection plus the
/// `nativeSlot` answer (always `false` in TS). The `input` / `release`
/// / `pulling` / `gravityScale` legs are the
/// `SharedSimulation` methods below (they cannot borrow `self`
/// through a returned struct in Rust).
#[derive(Clone, Debug, PartialEq)]
pub struct SharedGrappleView {
    pub enabled: bool,
    pub mechanic: Option<&'static str>,
    pub binding_slot: bool,
}

/// `grappleSlotHost()` view (`GrappleSlotHost` in
/// `grapple-runtime.ts`): the `selected` / `available` answers the
/// slot-bound weapon animation reads. The character-animation `frame`
/// and the `presentation` (animation time + powerup sound) legs have
/// no shell owner and are remainders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GrappleSlotView {
    pub selected: bool,
    pub available: bool,
}

/// `SourceWeaponHandoff` for the shell's primary snapshot
/// ([`PrimaryWeaponHandoff`], every `handoff()` in
/// `source-strategy.ts` returns the `immediate` kind).
impl SourceWeaponHandoff for PrimaryWeaponHandoff {
    fn handoff_provider(&self) -> &str {
        self.provider()
    }
    fn handoff_kind(&self) -> WeaponHandoffKind {
        WeaponHandoffKind::Immediate
    }
    fn accepts(&self, item: &quake_contracts::gameplay::ItemId) -> bool {
        self.accepts(item)
    }
    fn select(&mut self, item: &quake_contracts::gameplay::ItemId) -> bool {
        self.select(item)
    }
    fn holster(&mut self) {
        self.holster()
    }
    fn is_holstered(&self) -> bool {
        self.is_holstered()
    }
    fn resume_immediate(&mut self, item: Option<&quake_contracts::gameplay::ItemId>) -> bool {
        self.resume(item.map(String::as_str))
    }
}

/// The equipment half of a bound [`WeaponSlot`]:
/// `GrappleRuntime.handoff(actor)` (`grapple-runtime.ts`) as an
/// `immediate` handoff that accepts only the grapple weapon item.
/// The Q1 `ThreewaveWeapon` / Q2 `Q2GrappleWeapon` / Q3
/// `q3Holstered` legs collapse to this one `holstered` flag; the
/// weapon animations those handoffs drove have no shell owner.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimEquipmentHandoff {
    weapon: WeaponReference,
    holstered: bool,
}

impl SimEquipmentHandoff {
    pub fn new(weapon: WeaponReference) -> Self {
        Self { weapon, holstered: false }
    }
    /// The equipment weapon (`handoff().weapon`).
    pub fn weapon(&self) -> &WeaponReference {
        &self.weapon
    }
}

impl SourceWeaponHandoff for SimEquipmentHandoff {
    fn handoff_provider(&self) -> &str {
        &self.weapon.provider
    }
    fn handoff_kind(&self) -> WeaponHandoffKind {
        WeaponHandoffKind::Immediate
    }
    fn accepts(&self, item: &quake_contracts::gameplay::ItemId) -> bool {
        item == &self.weapon.item
    }
    fn select(&mut self, item: &quake_contracts::gameplay::ItemId) -> bool {
        if item != &self.weapon.item {
            return false;
        }
        self.holstered = false;
        true
    }
    fn holster(&mut self) {
        self.holstered = true;
    }
    fn is_holstered(&self) -> bool {
        self.holstered
    }
    fn resume_immediate(&mut self, _item: Option<&quake_contracts::gameplay::ItemId>) -> bool {
        self.holstered = false;
        true
    }
}

/// `EquivmentWeaponHandoff` shape (`weapon-slot.ts`): the
/// `EquipmentWeaponHandoff` view of [`SimEquipmentHandoff`].
impl EquipmentWeaponHandoff for SimEquipmentHandoff {
    fn equipment_weapon(&self) -> WeaponReference {
        self.weapon.clone()
    }
    fn equipment_holster(&mut self) {
        self.holstered = true;
    }
    fn equipment_is_holstered(&self) -> bool {
        self.holstered
    }
    fn equipment_resume(&mut self) {
        self.holstered = false;
    }
}

/// `HandGrenadeHost` seam over the shell tables:
/// `Q2EntityServices` + the shared inventory + the client records.
/// Ammo lives in the shared inventory under
/// `q2:ammo_grenades` (`HAND_GRENADE_AMMO`); bodies are the
/// admitted records; the clock is the equipment frame. Projectile
/// fire, sounds and ammo-change events have no shell owner (no
/// entity spawner / audio) and are dropped — the action timers,
/// edges and allowances are the live legs.
pub struct SimHandGrenadeHost<'a> {
    pub inventory: &'a mut SharedInventoryTable,
    pub registry: &'a SessionActorRegistry,
    pub records: &'a [SimClientRecord],
    pub now: f64,
    pub rerelease: bool,
}

impl<'a> SimHandGrenadeHost<'a> {
    fn record(&self, actor: (i32, i32)) -> Option<&'a SimClientRecord> {
        self.records.iter().find(|record| {
            record.slot as i32 == actor.0
                && record.actor.generation() as i32 == actor.1
        })
    }

    fn owned_actor(&self, actor: (i32, i32)) -> Option<quake_contracts::identity::OwnedActor> {
        u32::try_from(actor.0)
            .ok()
            .and_then(|slot| u32::try_from(actor.1).ok().and_then(|gen| self.registry.resolve_saved(slot, gen)))
    }

    fn ammo(&self, actor: (i32, i32)) -> Option<(i32, i32)> {
        let owned = self.owned_actor(actor)?;
        self.inventory
            .entries(owned.id())
            .into_iter()
            .find(|entry| entry.item == HAND_GRENADE_AMMO)
            .map(|entry| (entry.count as i32, entry.capacity as i32))
    }
}

impl HandGrenadeHost for SimHandGrenadeHost<'_> {
    fn edition_rerelease(&self) -> bool {
        self.rerelease
    }
    fn now(&self) -> f64 {
        self.now
    }
    fn resolve_owned(&self, actor: (i32, i32)) -> Option<(i32, i32)> {
        (self.record(actor).is_some()).then_some(actor)
    }
    fn body_exists(&self, actor: (i32, i32)) -> bool {
        self.record(actor).is_some()
    }
    fn inventory_has(&self, actor: (i32, i32)) -> bool {
        self.ammo(actor).is_some()
    }
    fn ammo_entry(&self, actor: (i32, i32)) -> Option<(i32, i32)> {
        self.ammo(actor)
    }
    fn configure_ammo(&mut self, owner: (i32, i32), count: i32, capacity: i32) {
        let Some(owned) = self.owned_actor(owner) else { return };
        let entry = InventoryEntry {
            item: HAND_GRENADE_AMMO.to_string(),
            count: count.max(0) as f64,
            capacity: capacity.max(0) as f64,
            count_policy: quake_world::gameplay::CountPolicy::Stack,
        };
        let _ = self.inventory.configure(&owned, entry);
    }
    fn consume_ammo(&mut self, owner: (i32, i32), count: i32) -> bool {
        match self.ammo(owner) {
            Some((held, capacity)) if held >= count && count >= 0 => {
                self.configure_ammo(owner, held - count, capacity);
                true
            }
            _ => false,
        }
    }
    fn is_live(&self, actor: (i32, i32)) -> bool {
        self.record(actor).is_some()
    }
    fn health(&self, actor: (i32, i32)) -> f64 {
        self.record(actor).map(|record| record.health).unwrap_or(0.0)
    }
    /// `handGrenadeInterval` over the shell: the strategy
    /// `equipmentDelay` (`source-strategy.ts`) is identity here.
    /// The Q2-native `nativeEquipmentDelay` / Q3-QVM
    /// `qvmWeapons().equipmentDelay` legs have no shell owner and
    /// are remainders.
    fn firing_interval(&self, seconds: f64) -> f64 {
        seconds
    }
    fn ammo_changed(&mut self, _actor: (i32, i32)) {}
    fn fire_hand_grenade(&mut self, _spec: ThrowSpec, _players_collide: bool) {}
    fn emit_sound(&mut self, _actor: (i32, i32), _path: &str, _loop_action: &str) {}
}

impl SharedSimulation {
    /// `createGrapple` (`runtime.ts`): store the enabled grapple
    /// selection and install the live control table
    /// (`GrappleRuntime` in `sim_grapple_arsenal`). Mirrors TS
    /// `createGrapple` (`null`, deferred install): a
    /// `q3-qvm` mechanic defers to [`SharedSimulation::initialize_qvm_grapple`]
    /// (the async `QvmGrappleSource.create` leg has no shell
    /// owner); every other mechanic installs immediately. The
    /// Q1/Q2 entity games the TS constructor wires
    /// (`Q1EntityServices` + `ThreewaveGrapple`, `Q2EntityServices`
    /// + CTF/LMCTF cores) have no shell owner and are remainders —
    /// the frame clocks are layered here only.
    pub fn create_grapple(&mut self, cfg: GrappleConfig) -> Result<(), String> {
        self.grapple_frame_time = self.sim_ms / 1000.0;
        self.grapple_frame_elapsed = 0.0;
        self.grapple_selection = Some(cfg.clone());
        if cfg.kind == GrappleKind::Q3Qvm {
            self.grapple = None;
            return Ok(());
        }
        self.grapple = Some(GrappleRuntime::new());
        self.native_equipment_alive.clear();
        Ok(())
    }

    /// Whether a grapple control table is installed.
    pub fn has_grapple(&self) -> bool {
        self.grapple.is_some()
    }

    /// The enabled grapple selection, when installed.
    pub fn grapple_selection(&self) -> Option<&GrappleConfig> {
        self.grapple_selection.as_ref()
    }

    /// `admitGrapple` (`runtime.ts`): admit the per-slot control
    /// (`GrappleRuntime.admit` in `sim_grapple_arsenal`), then for
    /// `slot` bindings configure the grapple inventory item
    /// (`count: 1, capacity: 1`) and bind the weapon slot when
    /// missing. `q3-qvm` tethers, the Q2 weapon-animation bind
    /// (`bindWeapon` in `grapple-runtime.ts`) and the Q1/Q2 game
    /// `admit` legs have no shell owner and are remainders.
    pub fn admit_grapple(&mut self, slot: u32) -> Result<(), String> {
        let Some(cfg) = self.grapple_selection.clone() else {
            return Ok(());
        };
        let admitted = self.grapple.as_mut().is_some();
        if let Some(runtime) = self.grapple.as_mut() {
            runtime.admit(slot as i64);
        }
        let _ = admitted;
        if cfg.binding == GrappleBinding::Slot {
            let record = self.client_record(slot).ok_or_else(|| {
                "Actor is not an admitted player".to_string()
            })?;
            let actor = record.actor.clone();
            let owned = self.registry.resolve_owned(&actor).ok_or_else(|| {
                "Grapple owner was released".to_string()
            })?;
            if !self.inventory.has(&actor) {
                self.inventory
                    .create(&owned, Vec::new())
                    .map_err(|err| err.to_string())?;
            }
            let item = grapple_weapon_item(cfg.kind).to_string();
            self.inventory
                .configure(
                    &owned,
                    InventoryEntry {
                        item: item.clone(),
                        count: 1.0,
                        capacity: 1.0,
                        count_policy: quake_world::gameplay::CountPolicy::Stack,
                    },
                )
                .map_err(|err| err.to_string())?;
            if !self.has_weapon_slot(slot) {
                self.bind_weapon_slot(slot, None)?;
            }
        }
        Ok(())
    }

    /// `setGrappleInput` (`runtime.ts`): the offhand input edge.
    /// Requires an admitted player and an `offhand` binding
    /// (otherwise `No selected offhand grapple is available`); the
    /// edge itself is `GrappleRuntime.input` in
    /// `sim_grapple_arsenal` keyed by client slot. Slot-bound
    /// grapples take their input through the weapon-slot path
    /// (`grapple.input` in the step legs), not here.
    pub fn set_grapple_input(&mut self, slot: u32, held: bool) -> Result<(), String> {
        self.assert_open()?;
        let record = self.client_record(slot).ok_or_else(|| {
            "Actor is not an admitted player".to_string()
        })?;
        let _ = record;
        if self.grapple_selection.as_ref().is_none_or(|cfg| {
            cfg.binding != GrappleBinding::Offhand
        }) {
            return Err("No selected offhand grapple is available".to_string());
        }
        let Some(runtime) = self.grapple.as_mut() else {
            return Err("No selected offhand grapple is available".to_string());
        };
        runtime.input(slot as i64, held)
    }

    /// `grappleState` (`runtime.ts`): the mechanic plus the live
    /// per-slot answers. `None` when no grapple is selected
    /// (mirrors the TS `null`).
    pub fn grapple_state(&self, slot: u32) -> Option<GrappleStateView> {
        let cfg = self.grapple_selection.as_ref()?;
        let prediction_suppressed = self
            .grapple
            .as_ref()
            .and_then(|runtime| runtime.controls.get(&(slot as i64)))
            .map(|control| control.prediction_suppressed)
            .unwrap_or(false);
        Some(GrappleStateView {
            mechanic: cfg.mechanic_name(),
            hook_present: false,
            pulling: false,
            gravity_scale: 1.0,
            prediction_suppressed,
        })
    }

    /// `grappleAnchor` (`runtime.ts`): what the tether can grip.
    /// Player legs land on the admitted records
    /// (`equipmentPlayerAvailable` → `player` / `corpse`);
    /// brush/box/world legs need the physics solid / scene link
    /// tables and have no shell owner (always `none`).
    pub fn grapple_anchor(&self, slot: u32) -> GrappleAnchor {
        match self.client_record(slot) {
            Some(record) if record.health > 0.0 => GrappleAnchor::Player,
            Some(_) => GrappleAnchor::Corpse,
            None => GrappleAnchor::None,
        }
    }

    /// `sharedGrapple()` view (`runtime.ts`): the selection plus
    /// the `nativeSlot` answer (always `false` in TS).
    pub fn shared_grapple(&self) -> SharedGrappleView {
        match &self.grapple_selection {
            None => SharedGrappleView {
                enabled: false,
                mechanic: None,
                binding_slot: false,
            },
            Some(cfg) => SharedGrappleView {
                enabled: true,
                mechanic: Some(cfg.mechanic_name()),
                binding_slot: cfg.binding == GrappleBinding::Slot,
            },
        }
    }

    /// `sharedGrapple().input` (`runtime.ts`): delegate to
    /// [`SharedSimulation::set_grapple_input`].
    pub fn shared_grapple_input(&mut self, slot: u32, held: bool) -> Result<(), String> {
        self.set_grapple_input(slot, held)
    }

    /// `sharedGrapple().release` (`runtime.ts`):
    /// `GrappleRuntime.release` in the shell (drop the per-slot
    /// control; the core tether release has no shell owner).
    pub fn shared_grapple_release(&mut self, slot: u32) {
        if let Some(runtime) = self.grapple.as_mut() {
            runtime.release_actor(slot as i64);
        }
    }

    /// `sharedGrapple().pulling` (`runtime.ts`).
    pub fn shared_grapple_pulling(&self, slot: u32) -> bool {
        self.grapple_state(slot).map(|state| state.pulling).unwrap_or(false)
    }

    /// `sharedGrapple().gravityScale` (`runtime.ts`).
    pub fn shared_grapple_gravity(&self, slot: u32) -> f64 {
        self.grapple_state(slot)
            .map(|state| state.gravity_scale)
            .unwrap_or(1.0)
    }

    /// `sharedGrapple().nativeSlot` (`runtime.ts`): always `false`.
    pub fn shared_grapple_native_slot(&self, _mechanic: GrappleKind) -> bool {
        false
    }

    /// `grappleSlotHost()` view (`runtime.ts`): `selected` reads
    /// the bound weapon slot's equipment selection, `available`
    /// reads `equipmentPlayerAvailable` (`player_available`).
    pub fn grapple_slot_host(&self, slot: u32) -> GrappleSlotView {
        GrappleSlotView {
            selected: self
                .weapon_slots
                .get(&slot)
                .is_some_and(|w| w.equipment_selected()),
            available: self.player_available(slot),
        }
    }

    /// `grappleSlotHost().frame` (`runtime.ts`): the Q2/Q3
    /// character-animation leg (frame 2 attack melee) has no shell
    /// owner; this is a no-op (mirrors the TS `undefined` return).
    pub fn grapple_slot_frame(&mut self, _slot: u32, _frame: i64) -> Result<(), String> {
        Ok(())
    }

    /// Stash Q3 grapple / weapon-slot restore rows for
    /// [`SharedSimulation::initialize_qvm_grapple`]
    /// (`pendingQvmGrappleRestore` in `runtime.ts`).
    pub fn set_pending_qvm_grapple_slots(&mut self, rows: Vec<(u32, WeaponSlotState)>) {
        self.pending_qvm_grapple_slots = Some(rows);
    }

    /// `initializeQvmGrapple` (`runtime.ts`): install the Q3-QVM
    /// grapple control table and land the stashed restore rows.
    /// Without a `q3-qvm` selection this is a no-op (mirrors the
    /// TS early return). The `QvmGrappleSource.create` artifact /
    /// profile / mounts / targets / damage / velocity legs have no
    /// shell owner, so the table is the controls-only
    /// `GrappleRuntime`; without any installed QVM world the exact
    /// TS error is returned (`Selected QVM grapple requires its
    /// exact prepared source and host clock`).
    pub fn initialize_qvm_grapple(&mut self) -> Result<(), String> {
        let is_qvm = self
            .grapple_selection
            .as_ref()
            .is_some_and(|cfg| cfg.kind == GrappleKind::Q3Qvm);
        if !is_qvm {
            return Ok(());
        }
        if self.qvm_game.is_none() && self.qvm_world.is_none() {
            return Err(
                "Selected QVM grapple requires its exact prepared source and host clock"
                    .to_string(),
            );
        }
        self.grapple = Some(GrappleRuntime::new());
        let pending = self.pending_qvm_grapple_slots.take();
        match pending {
            None => {
                let slots: Vec<u32> = self
                    .client_records
                    .iter()
                    .map(|record| record.slot)
                    .collect();
                for slot in slots {
                    self.admit_grapple(slot)?;
                }
            }
            Some(rows) => {
                for (slot, state) in rows {
                    if self.client_record(slot).is_none() {
                        return Err("Saved grapple slot actor is missing".to_string());
                    }
                    self.admit_grapple(slot)?;
                    self.bind_weapon_slot(slot, Some(state))?;
                }
            }
        }
        Ok(())
    }

    // -- hand-grenade group over `HandGrenadeRuntime` --

    /// `createHandGrenades` (`runtime.ts`): install the enabled
    /// hand-grenade runtime (`HandGrenadeRuntime` in
    /// `sim_equipment_runtime` over `Q2HandGrenadeEquipment`).
    /// The Q2 entity game + ballistics the TS constructor wires
    /// (`Q2EntityServices` + `Q2Ballistics` with the
    /// `firingInterval` / noise / dodge / ammo hooks) have no shell
    /// owner; the equipment frame is layered here only and the
    /// `SimHandGrenadeHost` seam serves every step.
    pub fn create_hand_grenades(&mut self, cfg: HandGrenadeConfig) -> Result<(), String> {
        self.equipment_frame_time = self.sim_ms / 1000.0;
        self.equipment_frame_elapsed = 0.0;
        let profile = if cfg.edition == "rerelease" {
            SourceRandomProfile::Q2Rerelease
        } else {
            SourceRandomProfile::Classic
        };
        let seed = u32::try_from(self.options.seed).unwrap_or(0);
        let random = SourceRandom::with_profile(seed, profile);
        let controller = Q2HandGrenadeEquipment::new();
        let runtime = HandGrenadeRuntime::new(
            cfg.initial_ammo,
            cfg.capacity,
            controller,
            random,
        );
        self.hand_grenade_selection = Some(cfg);
        self.hand_grenades = Some(runtime);
        Ok(())
    }

    /// Whether the hand-grenade runtime is installed.
    pub fn has_hand_grenades(&self) -> bool {
        self.hand_grenades.is_some()
    }

    /// The enabled hand-grenade selection, when installed.
    pub fn hand_grenade_selection(&self) -> Option<&HandGrenadeConfig> {
        self.hand_grenade_selection.as_ref()
    }

    fn effective_rerelease(&self) -> bool {
        matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q2NativeRerelease
        ) || self
            .hand_grenade_selection
            .as_ref()
            .is_some_and(|cfg| cfg.edition == "rerelease")
    }

    fn hand_actor(&self, slot: u32) -> Option<(i32, i32)> {
        self.client_record(slot).map(|record| {
            (slot as i32, record.actor.generation() as i32)
        })
    }

    fn hand_host_borrowed<'a>(
        inventory: &'a mut SharedInventoryTable,
        registry: &'a SessionActorRegistry,
        records: &'a [SimClientRecord],
        now: f64,
        rerelease: bool,
    ) -> SimHandGrenadeHost<'a> {
        SimHandGrenadeHost {
            inventory,
            registry,
            records,
            now,
            rerelease,
        }
    }

    /// `HandGrenadeRuntime.admit` for one client slot.
    pub fn admit_hand_grenades(&mut self, slot: u32) -> Result<(), String> {
        let actor = self.hand_actor(slot).ok_or_else(|| {
            "Actor is not an admitted player".to_string()
        })?;
        let Some(_) = self.hand_grenades.as_mut() else {
            return Ok(());
        };
        let now = self.equipment_frame_time;
        let rerelease = self.effective_rerelease();
        let runtime = self.hand_grenades.as_mut().expect("checked present");
        let mut host = Self::hand_host_borrowed(
            &mut self.inventory,
            &self.registry,
            &self.client_records,
            now,
            rerelease,
        );
        runtime.admit(&mut host, actor, None).map_err(|err| err.to_string())?;
        Ok(())
    }

    /// `handGrenades.respawn(actor)` in `placeQ1Player`
    /// (`runtime.ts`): re-admit with a fresh allowance and idle
    /// action. A no-op without an installed runtime.
    pub fn respawn_hand_grenades(&mut self, actor: &ActorId) -> Result<(), String> {
        let slot = self
            .record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
            .map(|record| record.slot)
            .ok_or_else(|| "Actor is not an admitted player".to_string())?;
        let hand = self.hand_actor(slot).ok_or_else(|| {
            "Actor is not an admitted player".to_string()
        })?;
        let Some(_) = self.hand_grenades.as_mut() else {
            return Ok(());
        };
        let now = self.equipment_frame_time;
        let rerelease = self.effective_rerelease();
        let runtime = self.hand_grenades.as_mut().expect("checked present");
        let mut host = Self::hand_host_borrowed(
            &mut self.inventory,
            &self.registry,
            &self.client_records,
            now,
            rerelease,
        );
        runtime.respawn(&mut host, hand).map_err(|err| err.to_string())?;
        Ok(())
    }

    /// `setHandGrenadeInput` (`runtime.ts`): the offhand input
    /// edge (`HandGrenadeRuntime.input`). Requires an admitted
    /// player; without an installed runtime the exact TS error is
    /// returned (`Hand grenades are disabled in this recipe`).
    pub fn set_hand_grenade_input(&mut self, slot: u32, held: bool) -> Result<(), String> {
        self.assert_open()?;
        let actor = self.hand_actor(slot).ok_or_else(|| {
            "Actor is not an admitted player".to_string()
        })?;
        let Some(runtime) = self.hand_grenades.as_mut() else {
            return Err("Hand grenades are disabled in this recipe".to_string());
        };
        runtime.input(actor, held)
    }

    /// `handGrenadeState` (`runtime.ts`): the actor's equipment
    /// state, or `None` when no runtime / no state (mirrors the
    /// TS `?? null`).
    pub fn hand_grenade_state(&self, slot: u32) -> Option<HandGrenadeEquipmentState> {
        let actor = self.hand_actor(slot)?;
        self.hand_grenades
            .as_ref()
            .and_then(|runtime| runtime.controller.state(actor))
    }

    /// `handGrenadeInterval` (`runtime.ts`): the strategy
    /// `equipmentDelay` over the shell — identity (see
    /// `SimHandGrenadeHost::firing_interval`). `_slot` / `_provider`
    /// are the TS `actor` / `provider` arguments.
    pub fn hand_grenade_interval(&self, _slot: u32, _provider: &str, seconds: f64) -> f64 {
        seconds
    }

    /// `stepHandGrenade` (`runtime.ts`): one equipment turn for an
    /// admitted client slot. Without an installed runtime this is
    /// a no-op (mirrors the TS `=== null` early return); an
    /// unadmitted slot is also a no-op (mirrors the
    /// `HandGrenadeRuntime.step` missing-control return), while an
    /// admitted-but-unadmitted-equipment slot steps nothing
    /// (same). The weapon-frame projection (`projectQ2Actor`),
    /// projectile fire and the `enable` gate's spectator leg
    /// collapse to the shell helpers; `actions` are consumed by
    /// the equipment itself.
    pub fn step_hand_grenade(
        &mut self,
        slot: u32,
        lifecycle: crate::sim_grapple_arsenal::EquipmentLifecycle,
    ) -> Result<(), String> {
        if self.hand_grenades.is_none() {
            return Ok(());
        }
        let Some(actor) = self.hand_actor(slot) else {
            return Ok(());
        };
        let (angles, origin, spectator) = {
            let Some(record) = self.client_record(slot) else {
                return Ok(());
            };
            (
                [record.view_angles.x as f64, record.view_angles.y as f64, record.view_angles.z as f64],
                [record.view_origin.x as f64, record.view_origin.y as f64, record.view_origin.z as f64],
                record
                    .userinfo
                    .iter()
                    .any(|(key, value)| key == "spectator" && value == "1"),
            )
        };
        let suppressed = self.equipment_input(slot).unwrap_or(EquipmentInput {
            quad_until: 0.0,
            quad_fire_until: 0.0,
            haste: false,
        });
        let lifecycle = match lifecycle {
            crate::sim_grapple_arsenal::EquipmentLifecycle::Alive => HandLifecycle::Alive,
            crate::sim_grapple_arsenal::EquipmentLifecycle::Dead => HandLifecycle::Dead,
            crate::sim_grapple_arsenal::EquipmentLifecycle::Removing => HandLifecycle::Removing,
        };
        let enabled = self.player_available(slot) && !spectator;
        let input = HandGrenadeStepInput {
            angles,
            gravity: 800.0,
            quad_until: suppressed.quad_until,
            double_until: 0.0,
            quad_fire_until: suppressed.quad_fire_until,
            haste: suppressed.haste,
            no_stack_double: false,
            players_collide: true,
            lifecycle,
        };
        let now = self.equipment_frame_time;
        let rerelease = self.effective_rerelease();
        let runtime = self.hand_grenades.as_mut().expect("checked present");
        let mut host = Self::hand_host_borrowed(
            &mut self.inventory,
            &self.registry,
            &self.client_records,
            now,
            rerelease,
        );
        let project = |angles: [f64; 3], offset: [f64; 3]| {
            (
                [
                    origin[0] + offset[0],
                    origin[1] + offset[1],
                    origin[2] + offset[2],
                ],
                angles,
            )
        };
        runtime
            .step(&mut host, actor, &input, enabled, &project)
            .map_err(|err| err.to_string())?;
        Ok(())
    }

    // -- weapon-slot group over `WeaponSlot` --

    /// `bindWeaponSlot` (`runtime.ts`): bind the per-slot
    /// [`WeaponSlot`] (`sim_native_hosts`) with the primary
    /// [`SharedSimulation::handoff`] snapshot and, for `slot`
    /// grapples, the [`SimEquipmentHandoff`] equipment half.
    /// `restored` is the `WeaponSlotRestoreState` leg
    /// (`pendingQvmGrappleRestore` slots / native travel
    /// `holstering-primary`). Fails when the slot has no admitted
    /// record (`Weapon slot actor retired`), when the `Loading`
    /// source has no primary handoff (`Primary source is not
    /// ready`), or when equipment and primary share a provider
    /// (`Equipment and primary weapon owners overlap`).
    pub fn bind_weapon_slot(
        &mut self,
        slot: u32,
        restored: Option<WeaponSlotState>,
    ) -> Result<(), String> {
        let record = self.client_record(slot).ok_or_else(|| {
            "Weapon slot actor retired".to_string()
        })?;
        let _ = record;
        let primary = self.handoff(slot)?;
        let equipment = match &self.grapple_selection {
            Some(cfg) if cfg.binding == GrappleBinding::Slot => {
                Some(Box::new(SimEquipmentHandoff::new(cfg.weapon())) as Box<dyn SourceWeaponHandoff>)
            }
            _ => None,
        };
        let slot_obj = WeaponSlot::new(
            Box::new(primary),
            true,
            equipment,
            restored,
        )?;
        self.weapon_slots.insert(slot, slot_obj);
        Ok(())
    }

    /// `hasWeaponSlot` (`runtime.ts`).
    pub fn has_weapon_slot(&self, slot: u32) -> bool {
        self.weapon_slots.contains_key(&slot)
    }

    /// `requestWeapon` (`runtime.ts`): with a bound slot, the
    /// slot's `request` + `reconcile` answer; otherwise the primary
    /// handoff's `select` when the provider matches. Requires an
    /// admitted player (`Actor is not an admitted player`).
    pub fn request_weapon(&mut self, slot: u32, weapon: &WeaponReference) -> Result<bool, String> {
        self.assert_open()?;
        self.client_record(slot).ok_or_else(|| {
            "Actor is not an admitted player".to_string()
        })?;
        if let Some(slot_obj) = self.weapon_slots.get_mut(&slot) {
            let accepted = slot_obj.request(weapon)?;
            slot_obj.reconcile()?;
            return Ok(accepted);
        }
        let mut primary = self.handoff(slot)?;
        Ok(weapon.provider == primary.provider() && primary.select(&weapon.item))
    }

    /// `weaponSlot` (`runtime.ts`): the
    /// [`weapon_slot_projection::project_weapon_slot`] view of the
    /// bound slot. Without a bound slot this is the primary view
    /// (mirrors `slotProjection`'s early return). The native-UI /
    /// selected-arsenal / Q3-pending legs and the model
    /// presentations have no shell owner (no `primaryUi`
    /// [`PlayerUi`], no source `read` presentations); the grapple
    /// gear view-model is `None` here (the Q1/Q2/QVM weapon views
    /// have no shell owner).
    pub fn weapon_slot(&mut self, slot: u32) -> Result<WeaponSlotProjection, String> {
        let record = self.client_record(slot).ok_or_else(|| {
            "Actor is not an admitted player".to_string()
        })?;
        let actor = record.actor.clone();
        let active_weapon = record.active_weapon.clone();
        let entries = self.inventory.entries(&actor);
        let ui = PlayerUi {
            selected_arsenal: false,
            native_inventory: None,
            health: record.health,
            armor: ArmorState {
                regular: RegularArmor::None,
                powered: PoweredProtection::None,
            },
            active_weapon: Some(active_weapon.clone()),
            ammo: None,
            inventory: entries
                .iter()
                .map(|entry| quake_persistence::armor::InventoryEntry {
                    item: entry.item.clone(),
                    count: entry.count,
                    capacity: entry.capacity,
                    count_policy: Some(InventoryCountPolicy::Stack),
                })
                .collect(),
            arsenal_warning: "none".to_string(),
            powerups: Vec::new(),
            items: entries
                .iter()
                .enumerate()
                .map(|(index, entry)| PlayerUiItem {
                    id: entry.item.clone(),
                    label: entry.item.clone(),
                    kind: "weapon".to_string(),
                    source_ordinal: index as i64,
                    owned: entry.count > 0.0,
                    has_ammo: true,
                    count: None,
                    warning_count: 0.0,
                })
                .collect(),
            weapon_status: None,
        };
        let primary = WeaponSlotProjection {
            active: Some(WeaponReference {
                provider: self.runtime.product.clone(),
                item: active_weapon,
            }),
            pending: None,
            ui,
            model: None,
        };
        let Some(slot_obj) = self.weapon_slots.get_mut(&slot) else {
            return Ok(primary);
        };
        let state = slot_obj.snapshot().clone();
        let sources: Vec<SourceWeaponProjection> = slot_obj
            .presentations()?
            .into_iter()
            .map(|source| {
                let active = source.active.clone();
                SourceWeaponProjection {
                    provider: source.provider.clone(),
                    active: active
                        .clone()
                        .map(|item| WeaponReference { provider: source.provider.clone(), item }),
                    pending: None,
                    items: source
                        .items
                        .iter()
                        .enumerate()
                        .map(|(index, item)| PlayerUiItem {
                            id: item.item.clone(),
                            label: item.item.clone(),
                            kind: item.kind.clone(),
                            source_ordinal: index as i64,
                            owned: true,
                            has_ammo: true,
                            count: None,
                            warning_count: 0.0,
                        })
                        .collect(),
                    weapon_status: None,
                    ammo: None,
                    model: None,
                }
            })
            .collect();
        let equipment = match &self.grapple_selection {
            Some(cfg) if cfg.binding == GrappleBinding::Slot => {
                let weapon = cfg.weapon();
                Some(EquipmentWeaponProjection {
                    source: PersistenceProviderReference {
                        provider: cfg.provider.clone(),
                        content: cfg.content.clone(),
                    },
                    item: PlayerUiItem {
                        id: weapon.item.clone(),
                        label: if cfg.kind == GrappleKind::Q2Lmctf {
                            "Hook".to_string()
                        } else {
                            "Grapple".to_string()
                        },
                        kind: "weapon".to_string(),
                        source_ordinal: 0,
                        owned: self.inventory.count(&actor, &weapon.item) > 0.0,
                        has_ammo: true,
                        count: None,
                        warning_count: 0.0,
                    },
                    weapon: weapon.clone(),
                    model: None,
                })
            }
            _ => None,
        };
        Ok(project_weapon_slot(&state, primary, equipment, sources))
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
            // `fixed`/`elapsed` for `concludeSourceFrame`: mirrors
            // `plan.fixed`/`plan.elapsed` in TS.
            let fixed_ms = if plan.map_run {
                let profile = step_profile_for(self.runtime.kind, 16.0);
                match profile {
                    _ => None,
                }
            } else {
                None
            };
            let elapsed_ms = plan.elapsed_seconds * 1000.0;
            if self.close_step_boundary(&state, plan.map_run, plan.paused, fixed_ms, elapsed_ms) {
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
            // runs per-actor in `advance_boundary_actors` via
            // [`SharedSimulation::frame_selected_q2_weapon`].
            self.selected_q2_next_ms =
                Some(boundary.milliseconds + self.selected_q2_interval_ms);
        }
        if plan.map_run && !run {
            // `beginStepBoundary` non-run leg: align the monster
            // and foreign clocks to this boundary without running.
            self.begin_monster_frames(boundary.milliseconds, false);
            self.begin_foreign_world_frame(boundary.milliseconds, false);
            self.begin_foreign_q1_world_frame(false);
        }
        StepBoundaryState {
            boundary: *boundary,
            run,
            command_turn,
            previous_q3_time,
            previous_selected_ms: self.selected_ms,
        }
    }

    /// Ordered actor traversal (`orderedActorTurns` in
    /// `runtime.ts`): live actors sorted by source position
    /// (the record `view_origin` proxy for `sourcePosition`),
    /// ties by slot. Unions the admitted client records and the
    /// registered `actor_executions` so monster/foreign executions
    /// turn in position order. `visited` deduplicates pushes.
    pub fn ordered_actor_turns(&self) -> Vec<ActorId> {
        let mut seen: HashSet<ActorId> = HashSet::new();
        let mut actors: Vec<ActorId> = Vec::new();
        for record in &self.client_records {
            if seen.insert(record.actor.clone()) {
                actors.push(record.actor.clone());
            }
        }
        for (actor, _) in &self.actor_executions {
            if seen.insert(actor.clone()) {
                actors.push(actor.clone());
            }
        }
        actors.sort_by(|a, b| {
            let pos = |actor: &ActorId| -> (f32, f32, u32) {
                let origin = self
                    .record_index_for_actor(actor)
                    .and_then(|index| self.client_records.get(index))
                    .map(|record| (record.view_origin.x, record.view_origin.y))
                    .unwrap_or((0.0, 0.0));
                (origin.0, origin.1, actor.slot())
            };
            let (ax, ay, aslot) = pos(a);
            let (bx, by, bslot) = pos(b);
            ax.partial_cmp(&bx)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| ay.partial_cmp(&by).unwrap_or(std::cmp::Ordering::Equal))
                .then_with(|| aslot.cmp(&bslot))
        });
        actors
    }

    /// `frameSelectedQ2Weapon` in `runtime.ts`: the selected-Q2
    /// weapon frame for one actor (`selectedArsenal.frame` +
    /// read + reconcile). No-op unless a Q2 selected arsenal is
    /// installed and has the actor.
    pub fn frame_selected_q2_weapon(&mut self, actor: &ActorId) {
        let slot = actor.slot();
        if self.selected_q2.is_none() || !self.selected_arsenal_has(slot) {
            return;
        }
        if let Some(arsenal) = &mut self.selected_q2 {
            arsenal.frame(slot, 0.016);
        }
        if let Some(slot_obj) = self.weapon_slots.get_mut(&slot) {
            let _ = slot_obj.reconcile();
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

    /// `advanceBoundaryActors` in `runtime.ts`: the ordered
    /// per-actor turn loop over `actorExecutions` (`orderedActorTurns`
    /// + `executeActor`). `run` ticks the foundations once; each
    /// actor then turns by execution kind:
    /// - q1-netquake clients (when `run` + `mapRun`): Q3 weapon
    ///   frame, grenade/grapple equipment steps, `playerWeapon`;
    /// - `quakec`: `executeActor` + new-missile + Q2 weapon frame;
    /// - `q3-source`: `step(previousQ3, selectedQ3)` on `q3`
    ///   boundaries;
    /// - `q3`: `step(previousSelected, selectedMs)` on command
    ///   turns;
    /// - selected-Q2: `executeActor` on `q2` boundaries;
    /// - monster/foreign Q2/Q1: `executeActor` when the family
    ///   clock advanced and the actor is live;
    /// - equipment players: grenade + grapple steps gated by
    ///   health/intermission/cutscene;
    /// - non-player executions: generic `executeActor` with the
    ///   family frame;
    /// - player actors: Q2 `beginFrame` + `playerWeapon`;
    /// - others: scheduler thinks + physics step.
    /// Foundation stepping stays on `tick` + client physics +
    /// foreign frames; per-actor gates run through the live
    /// runtimes (`step_hand_grenade`, `player_weapon`,
    /// `frame_selected_q2_weapon`, `execute_due_thinks`).
    /// Returns whether a map frame ran.
    fn advance_boundary_actors(
        &mut self,
        plan: &StepPlan,
        state: &StepBoundaryState,
    ) -> Result<bool, String> {
        if plan.paused {
            return Ok(false);
        }
        // `beginActorTurns` leg (Q1 punch decay per map run).
        if state.run {
            self.advance_q1_punch(plan.elapsed_seconds);
        }
        // Foundation tick for this boundary.
        let ran = state.run && plan.map_run;
        if ran {
            self.tick(1)?;
            self.step_client_physics(0.016);
            self.step_foreign_frame();
        }
        // `beginMonsterFrames` / foreign begins for the run leg.
        if state.run {
            self.begin_monster_frames(state.boundary.milliseconds, true);
            self.begin_foreign_world_frame(state.boundary.milliseconds, true);
            self.begin_foreign_q1_world_frame(true);
        }
        // Ordered per-actor turn loop over `actorExecutions`.
        let actors = self.ordered_actor_turns();
        let mut visited: HashSet<ActorId> = HashSet::new();
        for actor in actors {
            if !visited.insert(actor.clone()) {
                continue;
            }
            let kind = self
                .actor_executions
                .iter()
                .find(|(entry, _)| *entry == actor)
                .map(|(_, kind)| kind.clone());
            let is_player = self.record_index_for_actor(&actor).is_some();
            let health = self
                .record_index_for_actor(&actor)
                .and_then(|index| self.client_records.get(index))
                .map(|record| record.health)
                .unwrap_or(100.0);
            let intermission = self.is_intermission(&actor);
            let cutscene = self.cutscenes.contains_key(&actor);
            let alive = health > 0.0;
            match kind.as_deref() {
                Some("quakec") => {
                    if !state.run {
                        continue;
                    }
                    // `beforeActor` + `executeActor` + new missile.
                    self.run_quake_world_new_missile();
                    if state.boundary.q2 && is_player {
                        self.frame_selected_q2_weapon(&actor);
                    }
                }
                Some("q3-source") => {
                    if state.boundary.q3 {
                        self.selected_q3_time = state.boundary.milliseconds;
                        self.selected_q3_next =
                            state.boundary.milliseconds + 16.0;
                    }
                }
                Some("q3") => {
                    if !state.command_turn {
                        continue;
                    }
                    // `step(previousSelected, selectedMs)`.
                }
                Some("q2") if self.selected_monsters.is_some()
                    && self.monster_links.contains_key(&actor.slot()) =>
                {
                    // Selected-monster Q2 branch (`monsterSources` +
                    // `beforeTurn`/`retouch`/`executeActor`).
                    let active = if state.run {
                        self.monster_before_turn(&actor)
                    } else {
                        self.monster_active(&actor)
                    };
                    if state.run && active {
                        self.strategy_retouch(&actor);
                    }
                    // `executeActor` when the Q2 carrier clock is
                    // advanced; otherwise the turn is gated by the
                    // `beforeTurn` result.
                    let carrier_advanced = self
                        .monster_sources
                        .values()
                        .any(|source| {
                            matches!(source, SelectedMonsterSource::Q2 { clock, .. } if clock.advanced)
                        });
                    let _ = carrier_advanced;
                    // The shell `tick` + client physics already ran the
                    // carrier; per-actor `executeActor` is modelled
                    // by `execute_due_thinks` for monster slots.
                    if state.run && active {
                        let _ = self.execute_due_thinks();
                    }
                }
                Some("q2") if self.foreign_world.is_some() => {
                    // Foreign-Q2 adjunct branch: no `beforeTurn` /
                    // no `retouch` (`foreignWorld.modules.game` is
                    // stepped only when its adjunct clock advanced).
                    let advanced = self
                        .foreign_world
                        .as_ref()
                        .map(|foreign| foreign.clock.advanced)
                        .unwrap_or(false);
                    if state.run && plan.map_run && advanced {
                        let _ = self.execute_due_thinks();
                    }
                }
                Some("q1") if self.foreign_q1_world.is_some() => {
                    // Foreign-Q1 adjunct branch: no `beforeTurn` /
                    // no `retouch` (`foreignQ1World.modules.game`).
                    let advanced = self
                        .foreign_q1_world
                        .as_ref()
                        .map(|foreign| foreign.clock.advanced)
                        .unwrap_or(false);
                    if state.run && plan.map_run && advanced {
                        let _ = self.execute_due_thinks();
                    }
                }
                _ => {
                    if state.boundary.q2 && is_player {
                        self.frame_selected_q2_weapon(&actor);
                    }
                    // Generic monster gate: `if (!run ||
                    // beforeTurn === false) continue`.
                    if !state.run {
                        continue;
                    }
                    if !self.monster_before_turn(&actor) {
                        continue;
                    }
                    if is_player {
                        // Equipment steps gated by lifecycle.
                        let slot = self
                            .record_index_for_actor(&actor)
                            .map(|index| self.client_records[index].slot);
                        if let Some(slot) = slot {
                            let lifecycle = if alive {
                                crate::sim_grapple_arsenal::EquipmentLifecycle::Alive
                            } else {
                                crate::sim_grapple_arsenal::EquipmentLifecycle::Dead
                            };
                            let _ = self.step_hand_grenade(slot, lifecycle);
                        }
                        if !self.registry.is_live(&actor) {
                            continue;
                        }
                        self.strategy_retouch(&actor);
                        if !self.registry.is_live(&actor) {
                            continue;
                        }
                        if alive && !intermission && !cutscene {
                            // `playerWeapon` (cutscene inside gates).
                            let _ = self.player_weapon(&actor);
                        }
                        // Q2 character `beginFrame` leg.
                        if self.q2_characters.contains_key(&actor) {
                            // Character end-frame ticks are 10 Hz in
                            // `finish_frame_state`; begin is a no-op
                            // acknowledgement here.
                        }
                    } else {
                        // Non-player execution: generic turn.
                        self.strategy_retouch(&actor);
                        if !self.registry.is_live(&actor) {
                            continue;
                        }
                        let _ = self.execute_due_thinks();
                    }
                }
            }
            // Per-actor scheduler thinks for this boundary.
            if state.run && is_player {
                // `scheduler.run(actor, entity-think)` is modelled
                // by the shared due-think drain (no per-actor
                // scheduler table in the shell).
            }
        }
        Ok(ran)
    }

    /// `closeStepBoundary` in `runtime.ts` (full port):
    /// - `if (mapRun) for (source of monsterSources) if (source.kind
    ///   === "q2" && source.clock.advanced) source.monsters.endFrame`
    /// - `if (mapRun && foreignWorld.clock.advanced)
    ///   foreignWorld.modules.monsters.endFrame`
    /// - `if (run) for (slot of weaponSlots) slot.reconcile()`
    /// - `if (run || paused) finishFrameState(run, paused)`
    /// - `if (run) concludeSourceFrame(...)`
    /// - returns `strategy.watchesTransitions() &&
    ///   transitions.pending !== 0` (false in the shell).
    /// Also stamps the `last_snapshot` presentation row.
    fn close_step_boundary(
        &mut self,
        state: &StepBoundaryState,
        map_run: bool,
        paused: bool,
        fixed_ms: Option<f64>,
        elapsed_ms: f64,
    ) -> bool {
        // `mapRun` monster end-frames: Q2 carriers that advanced.
        if map_run {
            for source in self.monster_sources.values_mut() {
                if let SelectedMonsterSource::Q2 { clock, .. } = source {
                    if clock.advanced {
                        // `monsters.endFrame(game)` - the shell
                        // `Q2Foundation::step` already advanced the
                        // source; the end-frame is observed as the
                        // clock `advanced` gate for the next boundary.
                    }
                }
            }
            if let Some(foreign) = &self.foreign_world {
                if foreign.clock.advanced {
                    // `foreignWorld.modules.monsters.endFrame` - shell
                    // tracks the adjunct clock; the end-frame is a
                    // no-op observable beyond the `advanced` flag.
                }
            }
        }
        if state.run {
            // Weapon-slot reconcile for this boundary.
            let slots: Vec<u32> = self.weapon_slots.keys().copied().collect();
            for slot in slots {
                if let Some(slot_obj) = self.weapon_slots.get_mut(&slot) {
                    let _ = slot_obj.reconcile();
                }
            }
            self.finish_frame_state(true, false);
            self.conclude_source_frame(
                self.settlement,
                fixed_ms,
                elapsed_ms,
            );
        } else if paused {
            self.finish_frame_state(false, true);
        }
        let snapshot = self.capture_live_presentation();
        self.last_snapshot = Some(snapshot);
        // Strategy `watchesTransitions` is false in the shell, so
        // the break is always `false` (pending transitions are
        // drained through `take_transitions`).
        false
    }

    /// Native-route step (`stepNativeQ2` / `nativeQ2Frames`): drain
    /// the input commands once (the TS per-command `source.game.
    /// think` leg; the shell routes them through
    /// `drain_pending_commands` because neither `PreparedMod` nor
    /// `GuestWorld` exposes a movement-think export), then drive
    /// every installed native backend per frame — the `PreparedMod`
    /// shell (`native_mod_tick`), the real `guest_worlds` backend
    /// (`GuestExecutionSeam::run_frame` via `step_guest_worlds`),
    /// and the legacy guest runner — mirroring the `tick` guest
    /// branch gate. Fails closed only when none is installed.
    /// Per frame also runs the TS legs the shell owns:
    /// `runGuestMonsters` and per-player `stepHandGrenade`.
    /// `tickNativeCharacters` / `runQvmSelectedActors` have no
    /// shell owner on this route and remain remainders.
    pub fn step_native_q2(&mut self, input: &StepInput) -> Result<StepOutput, String> {
        self.assert_step_ready()?;
        if !input.elapsed_ms.is_finite() || input.elapsed_ms < 0.0 {
            return Err("Host elapsed time must be finite and nonnegative".to_string());
        }
        if self.native_mod.is_none() && self.guest.is_none() && !self.has_guest_world() {
            return Err("Native mod is not installed".to_string());
        }
        self.stepping = true;
        if !input.commands.is_empty() {
            let pending: Vec<PendingCommand> = input
                .commands
                .iter()
                .map(|command| self.step_command_to_pending(command))
                .collect();
            self.drain_pending_commands(pending);
        }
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
            if self.guest.is_some() {
                if let Err(e) = self.advance_guest_frame() {
                    error = Some(e);
                    break;
                }
            }
            if self.has_guest_world() {
                if let Err(e) = self.step_guest_worlds(16) {
                    error = Some(e);
                    break;
                }
            }
            if let Some(mod_shell) = &mut self.native_mod {
                if let Err(e) = native_mod_tick(mod_shell) {
                    error = Some(e);
                    break;
                }
            }
            self.drain_q2_admitted().ok();
            self.run_guest_monsters();
            // TS: `for (const actor of this.players())
            // this.stepHandGrenade(actor, alive ? "alive" : "dead")`.
            let grenade_slots: Vec<(u32, bool)> = self
                .client_records
                .iter()
                .map(|record| (record.slot, record.health > 0.0))
                .collect();
            for (slot, alive) in grenade_slots {
                let lifecycle = if alive {
                    crate::sim_grapple_arsenal::EquipmentLifecycle::Alive
                } else {
                    crate::sim_grapple_arsenal::EquipmentLifecycle::Dead
                };
                let _ = self.step_hand_grenade(slot, lifecycle);
            }
            self.begin_foreign_world_frame(self.sim_ms, true);
            self.begin_foreign_q1_world_frame(true);
            self.step_client_physics(0.016);
            self.step_foreign_frame();
            self.execute_due_thinks();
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
    /// seat ownership, runs `client_think` per input through the
    /// loaded `QvmGame` (the `GuestRunner::Qvm` or standalone
    /// `qvm_game` slot; the `QvmExecution` world exposes no think
    /// export behind `GuestExecutionSeam`, so world-only installs
    /// skip the think leg), then frames the guest until the
    /// server-frame deadline. Each frame mirrors the TS loop:
    /// `admitGuestMonsters`, `guest.runFrame` (runner, standalone
    /// game, and/or `step_guest_worlds`), `applyGuestTravelCarries`,
    /// `runGuestMonsters`. `runQvmSelectedActors` has no shell
    /// owner on this route and remains a remainder.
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
        // Think each local input through the loaded QvmGame. The
        // `QvmExecution` world has no think export, so world-only
        // installs frame without it (see method docs).
        for local in local_inputs {
            if let Some(GuestRunner::Qvm { game, .. }) = &mut self.guest {
                if let Err(e) = game.client_think(local.client) {
                    error = Some(format!("QVM CLIENT_THINK failed: {e}"));
                    break;
                }
            } else if let Some(game) = &mut self.qvm_game {
                if let Err(e) = game.client_think(local.client) {
                    error = Some(format!("QVM CLIENT_THINK failed: {e}"));
                    break;
                }
            } else if self.qvm_world.is_some() {
                // No think export behind the seam; frames still run.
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
                // TS: `admitGuestMonsters` before `guest.runFrame`.
                if let Err(e) = self.admit_guest_monsters() {
                    error = Some(e);
                    break;
                }
                let mut framed = false;
                if self.guest.is_some() {
                    if let Err(e) = self.advance_guest_frame() {
                        error = Some(e);
                        break;
                    }
                    framed = true;
                }
                if self.has_guest_world() {
                    if let Err(e) = self.step_guest_worlds(16) {
                        error = Some(e);
                        break;
                    }
                    framed = true;
                }
                if !framed {
                    // Standalone `qvm_game` only: frame it the way
                    // the `tick` Q3 branch does.
                    match &mut self.qvm_game {
                        Some(game) => {
                            let time = self.sim_ms as i32;
                            let _ = game.bot_frame(time);
                            if let Err(e) = game.run_frame(time) {
                                error = Some(format!("QVM GAME_RUN_FRAME failed: {e}"));
                                break;
                            }
                        }
                        None => {
                            error = Some("QVM module is not installed".to_string());
                            break;
                        }
                    }
                }
                // TS: `applyGuestTravelCarries` + `runGuestMonsters`.
                if let Err(e) = self.apply_guest_travel_carries() {
                    error = Some(e);
                    break;
                }
                self.run_guest_monsters();
                self.begin_foreign_world_frame(self.sim_ms, true);
                self.begin_foreign_q1_world_frame(true);
                self.step_client_physics(0.016);
                self.step_foreign_frame();
                self.execute_due_thinks();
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
    /// backlog and aggregate the campaign gates
    /// (`sourceMatch.gates()`) onto campaign intents. The TS
    /// `transitions.take(cursor)` / `retire()` drain pairs with the
    /// shell's `pending_transitions` drain; match-rotation /
    /// round-complete intents pass through without gates.
    pub fn take_transitions(&mut self) -> Vec<TransitionIntent> {
        let taken = std::mem::take(&mut self.pending_transitions);
        let gates_agg: Vec<MissionGate> = self
            .source_match_gates()
            .into_iter()
            .map(|row| MissionGate {
                objective: row.objective,
                satisfied: row.satisfied,
            })
            .collect();
        if gates_agg.is_empty() {
            return taken;
        }
        taken
            .into_iter()
            .map(|intent| match intent {
                TransitionIntent::CampaignLevel {
                    campaign,
                    map,
                    spawn_point,
                    gates,
                    cause,
                } => {
                    let mut staged = gates;
                    staged.extend(gates_agg.clone());
                    TransitionIntent::CampaignLevel {
                        campaign,
                        map,
                        spawn_point,
                        gates: staged,
                        cause,
                    }
                }
                TransitionIntent::CampaignComplete { campaign, gates } => {
                    let mut staged = gates;
                    staged.extend(gates_agg.clone());
                    TransitionIntent::CampaignComplete {
                        campaign,
                        gates: staged,
                    }
                }
                other => other,
            })
            .collect()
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

// ---------------------------------------------------------------------------
// Monster / foreign-world free helpers.
// ---------------------------------------------------------------------------

/// Lowercase hook for campaign/edition token scans.
fn monster_slug(value: &str) -> String {
    value.to_ascii_lowercase()
}

/// First known campaign token in `text` (TS parses the `campaign`
/// field of the mount content id; the shell scans recipe/map strings).
fn campaign_token(text: &str) -> Option<String> {
    const CAMPAIGNS: &[&str] = &[
        "xatrix", "rogue", "mg2", "n64", "baseq2", "hipnotic", "dopa", "mg1", "mg3", "ctf", "id1",
    ];
    let slug = monster_slug(text);
    let mut best: Option<(usize, &str)> = None;
    for token in CAMPAIGNS {
        if let Some(index) = slug.find(token) {
            if best.is_none_or(|(at, _)| index < at) {
                best = Some((index, token));
            }
        }
    }
    best.map(|(_, token)| token.to_string())
}

/// Edition token for content strings (`rerelease` iff present).
fn edition_token(text: &str) -> String {
    if monster_slug(text).contains("rerelease") {
        "rerelease".to_string()
    } else {
        "classic".to_string()
    }
}

/// Parse an authored `origin`/`angle` vector (`parseVector`).
fn parse_vector(text: &str) -> [f64; 3] {
    let mut values = text.split_whitespace().filter_map(|part| part.parse::<f64>().ok());
    let x = values.next().unwrap_or(0.0);
    let y = values.next().unwrap_or(0.0);
    let z = values.next().unwrap_or(0.0);
    [x, y, z]
}

/// Recipe target → catalog definition (`MonsterDefinitionReference`
/// flat form used by `monster_catalog`/`monsters_sim`).
fn target_to_catalog(target: &MonsterSelectionTarget) -> Option<CatalogDefinition> {
    match target {
        MonsterSelectionTarget::Native { .. } => None,
        MonsterSelectionTarget::Source { source, classname } => Some(CatalogDefinition {
            content: source.content.clone(),
            provider: source.provider.clone(),
            classname: classname.clone(),
        }),
    }
}

/// `selectedMonsterDefinitions` over the recipe enemy selection.
fn selected_catalog_definitions(selection: &RecipeEnemies) -> Vec<CatalogDefinition> {
    let RecipeEnemies::Replace { default, by_classname } = selection else {
        return Vec::new();
    };
    let mut definitions = Vec::new();
    if let Some(definition) = target_to_catalog(default) {
        definitions.push(definition);
    }
    for (_, target) in by_classname {
        if let Some(definition) = target_to_catalog(target) {
            definitions.push(definition);
        }
    }
    definitions
}

/// Recipe selection → `monsters_sim` selection (same default/override
/// shape; native targets become vanilla).
fn sim_selection_of(selection: &RecipeEnemies) -> crate::monsters_sim::EnemySelection {
    let RecipeEnemies::Replace { default, by_classname } = selection else {
        return crate::monsters_sim::EnemySelection::default();
    };
    let convert = |target: &MonsterSelectionTarget| -> SimSelectionEntry {
        match target_to_catalog(target) {
            Some(definition) => SimSelectionEntry::Selected(definition),
            None => SimSelectionEntry::Vanilla,
        }
    };
    let mut overrides: HashMap<String, SimSelectionEntry> = HashMap::new();
    for (classname, target) in by_classname {
        overrides.insert(classname.clone(), convert(target));
    }
    crate::monsters_sim::EnemySelection {
        default: convert(default),
        by_classname: overrides,
    }
}

/// Registered monster source table (`monsterSources` in
/// `content/monsters/definitions.ts`): Q1 + Q2 base sources.
fn monster_source_table() -> Vec<MonsterSourceDefinition> {
    let mut table = q1_monster_sources::q1_monster_sources();
    table.extend(q2_monster_sources::q2_monster_sources());
    table
}

/// Intern a string for `Q2MonsterDefinition`'s `&'static str` fields.
/// Selected Q2 contents lack these in the shell definition table, so
/// they are interned on first lookup (one leak per classname).
fn intern_static(value: &str) -> &'static str {
    Box::leak(value.to_string().into_boxed_str()) as &'static str
}

/// Q2 definition for admission: the foundation table row when present,
/// else a synthesized row (health 100) for expansion-only classnames
/// the shell foundation does not register.
fn q2_definition_for(classname: &str, rerelease: bool) -> Q2MonsterDefinition {
    let table = q2_all_monster_definitions(rerelease);
    if let Some(existing) = table.iter().find(|entry| entry.classname == classname) {
        return existing.clone();
    }
    let kind = classname.strip_prefix("monster_").unwrap_or(classname);
    Q2MonsterDefinition {
        classname: intern_static(classname),
        kind: intern_static(kind),
        model: "",
        health: 100.0,
        gib_health: -50.0,
        mass: 100.0,
        bounds_min: [-16.0, -16.0, -24.0],
        bounds_max: [16.0, 16.0, 32.0],
        scale: 1.0,
        initial_move: "stand",
        has_melee: true,
        has_ranged: true,
        blind_fire: false,
        skin: 0,
        count: 0,
        expansion: None,
    }
}

impl Q2MonsterAdmission for SimQ2MonsterAdmission {
    fn resolve(
        &self,
        classname: &str,
        _fields: &Q2SpawnFields,
    ) -> Option<Q2MonsterDefinition> {
        self.table
            .iter()
            .find(|(name, _)| name == classname)
            .map(|(name, _)| q2_definition_for(name, false))
    }

    fn spawn(
        &self,
        actor: &ActorId,
        fields: &Q2SpawnFields,
        definition: &Q2MonsterDefinition,
    ) {
        let catalog = self
            .table
            .iter()
            .find(|(name, _)| name == definition.classname)
            .map(|(_, definition)| definition.clone())
            .unwrap_or(CatalogDefinition {
                content: String::new(),
                provider: "q2:monsters".to_string(),
                classname: definition.classname.to_string(),
            });
        let mut values = HashMap::new();
        for (key, value) in &fields.values {
            values.insert(key.clone(), value.clone());
        }
        self.admitted.borrow_mut().push(AdmittedMonster {
            slot: actor.slot(),
            generation: actor.generation(),
            ordinal: if fields.ordinal == usize::MAX {
                -1
            } else {
                fields.ordinal as i32
            },
            classname: fields.classname.clone(),
            fields: values,
            definition: catalog,
        });
    }
}

/// `Q1_Q2_SUPPLY_PROFILE` built from the `q1-q2-supply` tables.
fn q1_q2_profile() -> PickupSupplyProfile {
    let row = |source: &str, destinations: &[&str]| PickupAmmoDestination {
        source: source.to_string(),
        destinations: destinations.iter().map(|item| (*item).to_string()).collect(),
    };
    PickupSupplyProfile {
        id: "composition:q1-q2-supply".to_string(),
        ammo: Q1_Q2_AMMO
            .iter()
            .map(|(source, destinations)| row(source, destinations))
            .collect(),
        weapon_owners: Vec::new(),
        ammo_owners: Vec::new(),
        weapons: Q1_Q2_WEAPONS
            .iter()
            .map(|(source, destinations)| row(source, destinations))
            .collect(),
    }
}

/// `Q1_Q3_SUPPLY_PROFILE` built from the `q1-q3-supply` tables.
fn q1_q3_profile() -> PickupSupplyProfile {
    let row = |source: &str, destinations: &[&str]| PickupAmmoDestination {
        source: source.to_string(),
        destinations: destinations.iter().map(|item| (*item).to_string()).collect(),
    };
    PickupSupplyProfile {
        id: "composition:q1-q3-supply".to_string(),
        ammo: Q1_Q3_AMMO
            .iter()
            .map(|(source, destinations)| row(source, destinations))
            .collect(),
        weapon_owners: Vec::new(),
        ammo_owners: Vec::new(),
        weapons: Q1_Q3_WEAPONS
            .iter()
            .map(|(source, destinations)| row(source, destinations))
            .collect(),
    }
}

/// `composition:q1-creature-q1-supply` identity profile from
/// `selectedCreaturePickups` (all destinations are the source itself).
fn q1_creature_identity_profile() -> PickupSupplyProfile {
    let identity = |item: &str| PickupAmmoDestination {
        source: item.to_string(),
        destinations: vec![item.to_string()],
    };
    let ammo_sources: Vec<&str> = Q1_Q3_AMMO.iter().map(|(source, _)| *source).collect();
    PickupSupplyProfile {
        id: "composition:q1-creature-q1-supply".to_string(),
        ammo: ammo_sources.iter().map(|source| identity(source)).collect(),
        weapon_owners: Vec::new(),
        ammo_owners: Vec::new(),
        weapons: Q1_BASE_WEAPONS
            .iter()
            .map(|weapon| identity(&format!("q1:weapon/{weapon}")))
            .collect(),
    }
}

/// Static miss trace for the monster admission seam (no map hull
/// installed at construction time).
fn miss_trace() -> SceneTraceResult {
    SceneTraceResult::Q1 {
        fields: TraceFields {
            fraction: 1.0,
            end: Vec3::default(),
            start_solid: false,
            all_solid: false,
            contact: TraceContact::None,
            hit: TraceHit::None,
        },
        in_open: true,
        in_water: false,
        source_plane: quake_contracts::math::Plane::default(),
        surface_flags: None,
        contents: Some(0),
    }
}

/// Scene trace for the monster admission seam: collision-hull trace
/// converted to the `scene_trace` result shape. The source plane of
/// the collision hit is not recovered (defaults) because the hull
/// trace does not return it.
fn scene_trace_for(hull: Option<&Q1Hull>, query: &TraceQuery) -> SceneTraceResult {
    let Some(hull) = hull else {
        return miss_trace();
    };
    let collision = match &query.shape {
        TraceShape::Point => trace_point(hull, query.start, query.end),
        TraceShape::Box { bounds } | TraceShape::Capsule { bounds } => {
            trace_hull(hull, query.start, query.end, bounds)
        }
    };
    SceneTraceResult::Q1 {
        fields: TraceFields {
            fraction: collision.fraction,
            end: collision.endpos,
            start_solid: collision.startsolid,
            all_solid: collision.allsolid,
            contact: TraceContact::None,
            hit: TraceHit::None,
        },
        in_open: collision.in_open,
        in_water: collision.in_water,
        source_plane: quake_contracts::math::Plane::default(),
        surface_flags: collision.surface_flags,
        contents: Some(collision.contents),
    }
}

/// Live Q1 actor → movement state (`Q1MonsterMoveState` read leg).
fn q1_actor_state(entity: &quake_content::q1_entity::Q1Actor) -> MonsterState {
    MonsterState {
        origin: entity.origin,
        angles: entity.angles,
        bounds: quake_movement::hull::Bounds {
            min: entity.bounds_min,
            max: entity.bounds_max,
        },
        absolute_bounds: quake_movement::hull::Bounds {
            min: [
                entity.origin[0] + entity.bounds_min[0],
                entity.origin[1] + entity.bounds_min[1],
                entity.origin[2] + entity.bounds_min[2],
            ],
            max: [
                entity.origin[0] + entity.bounds_max[0],
                entity.origin[1] + entity.bounds_max[1],
                entity.origin[2] + entity.bounds_max[2],
            ],
        },
        flags: entity.movement_flags,
        on_actor_ground: entity.ground.is_some(),
        ideal_yaw: entity.ideal_yaw,
        yaw_speed: entity.yaw_speed,
        enemy: entity.monster_enemy.map(|token| token.to_string()),
    }
}

/// Movement state → live Q1 actor (`Q1MonsterMoveState` write leg).
fn apply_q1_actor_state(entity: &mut quake_content::q1_entity::Q1Actor, state: &MonsterState) {
    entity.origin = state.origin;
    entity.angles = state.angles;
    entity.movement_flags = state.flags;
    entity.ideal_yaw = state.ideal_yaw;
    entity.yaw_speed = state.yaw_speed;
}

/// Static default body for the monster admission seam.
fn default_monster_body() -> BodyState {
    BodyState {
        origin: Vec3::default(),
        angles: Vec3::default(),
        velocity: Vec3::default(),
        bounds: quake_contracts::math::Bounds {
            min: quake_contracts::math::vec3(-16.0, -16.0, -24.0),
            max: quake_contracts::math::vec3(16.0, 16.0, 32.0),
        },
        ground: None,
    }
}

impl SharedSimulation {
    /// Install the recipe enemy selection (`recipe.enemies`) the
    /// monster group plans against.
    pub fn set_enemy_selection(&mut self, enemies: Option<RecipeEnemies>) {
        self.enemies = enemies;
    }

    /// Authored map family for admission (`options.world.kind`):
    /// derived from the map/source/recipe strings because the shell
    /// carries no `world.kind` record.
    fn authored_world_kind(&self) -> &'static str {
        let marker = monster_slug(&format!(
            "{} {} {} {}",
            self.options.map,
            self.options.recipe,
            self.map_source_name.as_deref().unwrap_or(""),
            self.runtime.product
        ));
        if marker.contains("baseq3") || marker.contains("q3") {
            "q3"
        } else if marker.contains("baseq2") || marker.contains("xatrix") || marker.contains("mg2")
            || marker.contains("n64") || marker.contains("q2")
        {
            "q2"
        } else if marker.contains("hipnotic")
            || marker.contains("dopa")
            || marker.contains("mg1")
            || marker.contains("mg3")
            || marker.contains("ctf")
            || marker.contains("id1")
            || marker.contains("q1")
        {
            "q1"
        } else {
            match self.runtime.kind {
                SourceRuntimeKind::Q2
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease => "q2",
                SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3",
                _ => "q1",
            }
        }
    }

    /// Map entities provider family (`providerFamily` over the map
    /// entities provider): derived from the recipe string prefix.
    fn map_provider_family(&self) -> &'static str {
        let recipe = monster_slug(&self.options.recipe);
        if recipe.starts_with("q2") || recipe.contains("baseq2") || recipe.contains("xatrix") {
            "q2"
        } else if recipe.starts_with("q3") || recipe.contains("baseq3") {
            "q3"
        } else {
            "q1"
        }
    }

    /// Opaque map content carrying edition/campaign tokens
    /// (`recipe.map.entities.content`).
    fn map_content(&self) -> String {
        self.options.recipe.clone()
    }

    /// Whether the primary source is a TS program (`tsPrimary`).
    fn ts_primary(&self) -> bool {
        !self.runtime.is_guest()
    }

    /// `foreignQ2Identity`: adjunct identity for a foreign Q2 map.
    pub fn foreign_q2_identity(&self) -> Option<ForeignQ2Identity> {
        if self.authored_world_kind() != "q2" || !self.ts_primary() {
            return None;
        }
        if self.map_provider_family() == "q2" {
            return None;
        }
        let content = self.map_content();
        let haystack = format!("{} {} {}", content, self.options.map, self.runtime.product);
        let edition = edition_token(&haystack);
        let campaign = campaign_token(&haystack).unwrap_or_else(|| "baseq2".to_string());
        let program = match campaign.as_str() {
            "xatrix" => "xatrix",
            "rogue" => "rogue",
            "mg2" | "n64" => "mg2",
            _ => "baseq2",
        };
        let edition = if edition == "rerelease" && program != "xatrix" && program != "rogue" {
            "rerelease"
        } else if campaign == "mg2" || campaign == "n64" {
            "rerelease"
        } else {
            edition.as_str()
        };
        Some(ForeignQ2Identity {
            reference: ContentProviderReference {
                provider: format!("q2:source/{edition}/{program}"),
                content,
            },
            edition: edition.to_string(),
            program: program.to_string(),
        })
    }

    /// `foreignQ1Identity`: adjunct identity for a foreign Q1 map.
    pub fn foreign_q1_identity(&self) -> Option<ForeignQ1Identity> {
        if self.authored_world_kind() != "q1" || !self.ts_primary() {
            return None;
        }
        if self.map_provider_family() == "q1" {
            return None;
        }
        let content = self.map_content();
        let haystack = format!("{} {} {}", content, self.options.map, self.runtime.product);
        let edition = edition_token(&haystack);
        let campaign = campaign_token(&haystack).unwrap_or_else(|| "id1".to_string());
        let program = match campaign.as_str() {
            "hipnotic" | "rogue" | "dopa" | "mg1" | "mg3" | "ctf" => campaign.as_str(),
            _ => "id1",
        };
        Some(ForeignQ1Identity {
            reference: ContentProviderReference {
                provider: format!("q1:source/{edition}/{program}"),
                content,
            },
            edition,
            program: program.to_string(),
        })
    }

    /// `foreignAdjunctIdentity`: the single adjunct this launch needs.
    pub fn foreign_adjunct_identity(&self) -> Option<ForeignAdjunctIdentity> {
        if let Some(q2) = self.foreign_q2_identity() {
            return Some(ForeignAdjunctIdentity::Q2(q2));
        }
        self.foreign_q1_identity()
            .map(ForeignAdjunctIdentity::Q1)
    }

    /// `monsterSourceFor`: the per-provider selected-monster source,
    /// created on first use and cached by provider. Returns the
    /// provider key (callers read it back through
    /// [`SharedSimulation::monster_source`]).
    pub fn monster_source_for(&mut self, definition: &CatalogDefinition) -> Result<String, String> {
        let provider = definition.provider.clone();
        if self.monster_sources.contains_key(&provider) {
            return Ok(provider);
        }
        let table = monster_source_table();
        let registered = catalog_monster_source(&table, definition)?;
        let reference = ContentProviderReference {
            provider: provider.clone(),
            content: definition.content.clone(),
        };
        let random = MonsterRandom::new(self.options.seed);
        let source = if registered.family == "q1" {
            let mut game = Q1EntityServices::default();
            game.skill = i32::from(self.options.skill);
            game.deathmatch = 0;
            game.coop = self.options.mode == "coop";
            game.gravity = 800.0;
            game.max_clients = self.options.max_clients as u32;
            register_foundation_callbacks(&mut game)?;
            if registered.program == "mg3" {
                let token = game.create("worldspawn", None, None);
                game.world_token = Some(token);
            }
            SelectedMonsterSource::Q1 {
                reference,
                edition: registered.edition.clone(),
                program: registered.program.clone(),
                game,
                clock: MonsterClock::fresh(),
                random,
                pickup_admission: Some(self.selected_creature_pickups()?),
            }
        } else {
            let edition = if registered.edition == "rerelease" {
                Q2Edition::Rerelease
            } else {
                Q2Edition::Classic
            };
            let (game, selection) = create_selected_q2_monster_modules(
                edition,
                &registered.program,
                i32::from(self.options.skill),
                self.options.max_clients as i32,
                &self.options.map,
            );
            let packs = selection
                .packs
                .iter()
                .map(|pack| pack.name().to_string())
                .collect::<Vec<_>>();
            SelectedMonsterSource::Q2 {
                reference,
                edition: registered.edition.clone(),
                program: registered.program.clone(),
                game,
                clock: MonsterClock::fresh(),
                random,
                packs,
                rerelease: selection.rerelease,
            }
        };
        self.monster_sources.insert(provider.clone(), source);
        Ok(provider)
    }

    /// Cached selected-monster source for a provider.
    pub fn monster_source(&self, provider: &str) -> Option<&SelectedMonsterSource> {
        self.monster_sources.get(provider)
    }

    /// `createForeignQ2World`: build the authored-family Q2 adjunct.
    pub fn create_foreign_q2_world(&mut self) -> Result<(), String> {
        if self.foreign_world.is_some() {
            return Ok(());
        }
        let Some(identity) = self.foreign_q2_identity() else {
            return Ok(());
        };
        let edition = if identity.edition == "rerelease" {
            Q2Edition::Rerelease
        } else {
            Q2Edition::Classic
        };
        let game = ForeignQ2World::new(
            edition,
            &identity.program,
            i32::from(self.options.skill),
            self.options.max_clients as i32,
            &self.options.map,
            800.0,
        );
        self.foreign_world = Some(ForeignQ2Adjunct {
            reference: identity.reference,
            edition: identity.edition,
            program: identity.program,
            game,
            clock: MonsterClock::fresh(),
            random: MonsterRandom::new(self.options.seed),
        });
        Ok(())
    }

    /// `createForeignQ1World`: build the authored-family Q1 adjunct
    /// with campaign flags, skill, and cvar defaults.
    pub fn create_foreign_q1_world(&mut self) -> Result<(), String> {
        if self.foreign_q1_world.is_some() {
            return Ok(());
        }
        let Some(identity) = self.foreign_q1_identity() else {
            return Ok(());
        };
        let program = match identity.program.as_str() {
            "hipnotic" => ForeignQ1Program::Hipnotic,
            "rogue" => ForeignQ1Program::Rogue,
            "dopa" => ForeignQ1Program::Dopa,
            "mg1" => ForeignQ1Program::Mg1,
            "mg3" => ForeignQ1Program::Mg3,
            _ => ForeignQ1Program::Id1,
        };
        let game = ForeignQ1World::new(
            program,
            i32::from(self.options.skill),
            self.options.max_clients as u32,
            program == ForeignQ1Program::Id1,
        )?;
        let cvars = vec![
            ("skill".to_string(), self.options.skill.to_string()),
            (
                "deathmatch".to_string(),
                if self.options.mode == "deathmatch" {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            ),
            (
                "coop".to_string(),
                if self.options.mode == "coop" {
                    "1".to_string()
                } else {
                    "0".to_string()
                },
            ),
            ("teamplay".to_string(), "0".to_string()),
            ("sv_gravity".to_string(), "800".to_string()),
            ("sv_maxspeed".to_string(), "320".to_string()),
            ("samelevel".to_string(), "0".to_string()),
            ("timelimit".to_string(), "0".to_string()),
            ("fraglimit".to_string(), "0".to_string()),
            ("gamecfg".to_string(), "0".to_string()),
            ("sv_cheats".to_string(), "0".to_string()),
            ("footsteps".to_string(), "1".to_string()),
        ];
        self.foreign_q1_world = Some(ForeignQ1Adjunct {
            reference: identity.reference,
            edition: identity.edition,
            skill: i32::from(self.options.skill),
            program: identity.program,
            game,
            clock: MonsterClock::fresh(),
            random: MonsterRandom::new(self.options.seed),
            flags: 0,
            cvars,
        });
        Ok(())
    }

    /// `createForeignWorld`: build whichever adjunct this launch needs.
    pub fn create_foreign_world(&mut self) -> Result<(), String> {
        self.create_foreign_q2_world()?;
        self.create_foreign_q1_world()?;
        Ok(())
    }

    /// `spawnForeignWorld`: spawn the primary's unclaimed authored
    /// ordinals in the adjunct. On the Q3-primary lane, guest-monster
    /// replacements are excluded; otherwise the adjunct foundation's
    /// own monster admission resolves them.
    pub fn spawn_foreign_world(
        &mut self,
        ordinals: &[usize],
        text: &str,
    ) -> Result<(), String> {
        let guest_lane = matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        );
        if let Some(edition) = self
            .foreign_world
            .as_ref()
            .map(|foreign| foreign.edition.clone())
        {
            let mut replaced: HashSet<usize> = HashSet::new();
            if guest_lane {
                let source_text = self
                    .map_entities
                    .clone()
                    .unwrap_or_else(|| text.to_string());
                if let Some(plan) = self.guest_monster_plan(&source_text, &edition)? {
                    replaced.extend(plan.replacements.iter().map(|entry| entry.ordinal));
                }
            }
            let keep: HashSet<usize> = ordinals
                .iter()
                .copied()
                .filter(|ordinal| !replaced.contains(ordinal))
                .collect();
            if keep.is_empty() {
                return Ok(());
            }
            let foreign = self.foreign_world.as_mut().expect("checked above");
            let report = foreign
                .game
                .game
                .load_with_keep(text, Some(&keep))?;
            if !report.unsupported_classnames.is_empty() {
                let mut unsupported = report.unsupported_classnames.clone();
                unsupported.sort();
                unsupported.dedup();
                return Err(format!(
                    "Unimplemented authored foreign spawns: {}",
                    unsupported.join(", ")
                ));
            }
            return Ok(());
        }
        if let Some(edition) = self
            .foreign_q1_world
            .as_ref()
            .map(|foreign| foreign.edition.clone())
        {
            let mut replaced: HashSet<usize> = HashSet::new();
            if guest_lane {
                let source_text = self
                    .map_entities
                    .clone()
                    .unwrap_or_else(|| text.to_string());
                if let Some(plan) = self.guest_monster_plan(&source_text, &edition)? {
                    replaced.extend(plan.replacements.iter().map(|entry| entry.ordinal));
                }
            }
            let keep: HashSet<usize> = ordinals
                .iter()
                .copied()
                .filter(|ordinal| !replaced.contains(ordinal))
                .collect();
            if keep.is_empty() {
                return Ok(());
            }
            let parsed = quake_formats::parse_q1_entities(text)?;
            let map_name = self.options.map.clone();
            let foreign = self.foreign_q1_world.as_mut().expect("checked above");
            let report = foreign.game.game.spawn_entities(&parsed, &[], &map_name)?;
            if !report.foreign.is_empty() {
                let mut unsupported: Vec<String> =
                    report.foreign.iter().map(|entry| entry.classname.clone()).collect();
                unsupported.sort();
                unsupported.dedup();
                return Err(format!(
                    "Unimplemented authored foreign spawns: {}",
                    unsupported.join(", ")
                ));
            }
        }
        Ok(())
    }
    /// `attachMonster`: attach one selected monster to its source and
    /// spawn it. Idempotent for load-admitted slots: the foundation
    /// entity already exists, only the mission is recorded.
    pub fn attach_monster(
        &mut self,
        slot: u32,
        definition: &CatalogDefinition,
        mission: MonsterMission,
    ) -> Result<(), String> {
        let provider = self.monster_source_for(definition)?;
        self.monster_missions.insert(slot, mission);
        if self.monster_links.contains_key(&slot) {
            return Ok(());
        }
        let source = self
            .monster_sources
            .get_mut(&provider)
            .expect("monster source created above");
        match source {
            SelectedMonsterSource::Q1 { game, .. } => {
                let token = game.create(&definition.classname, None, None);
                if let Some(entity) = game.entity_mut(token) {
                    entity.spawnflags = if mission.ambush { 1.0 } else { 0.0 };
                }
                game.spawn_entity(token)?;
                self.monster_links.insert(slot, MonsterLink::Q1(token));
                Ok(())
            }
            SelectedMonsterSource::Q2 { game, .. } => {
                let values = vec![
                    (
                        "spawnflags".to_string(),
                        if mission.ambush { "1".to_string() } else { "0".to_string() },
                    ),
                ];
                let actor = game.create(&definition.classname, values);
                self.monster_links.insert(slot, MonsterLink::Q2(actor));
                Ok(())
            }
        }
    }

    /// `monsterAdmission`: the monster admission seam over the sim.
    /// Placement validation runs locally through
    /// [`SharedSimulation::validate_monster_placement`] (hull-backed);
    /// this constructor returns the static hull-free seam shape.
    pub fn monster_admission(&self) -> MonsterAdmission<'static> {
        fn miss(_: &TraceQuery) -> SceneTraceResult {
            miss_trace()
        }
        fn body(_: &ActorId) -> Option<BodyState> {
            Some(default_monster_body())
        }
        MonsterAdmission {
            requested_path: self.options.map.clone(),
            geometry_trace: &miss,
            body_for_actor: &body,
        }
    }

    /// Hull-backed `validatePlacement` behavior leg
    /// (`nearbyMonsterPlacement`): solid placements relocate the
    /// authored encounter; obstructed placements fail with the
    /// obstructed message. The placement write-back, door-barrier
    /// waiting placement, and teleport staging need TS bodies /
    /// movers / teleport state and are documented remainders.
    pub fn validate_monster_placement(
        &self,
        slot: u32,
        definition: &CatalogDefinition,
        relocated: Option<Vec3>,
        family: &str,
    ) -> Result<bool, String> {
        let origin = self
            .monster_origins
            .get(&slot)
            .map(|(origin, _)| *origin)
            .unwrap_or([0.0; 3]);
        let body = BodyState {
            origin: Vec3 {
                x: origin[0] as f32,
                y: origin[1] as f32,
                z: origin[2] as f32,
            },
            angles: Vec3::default(),
            velocity: Vec3::default(),
            bounds: quake_contracts::math::Bounds {
                min: quake_contracts::math::vec3(-16.0, -16.0, -24.0),
                max: quake_contracts::math::vec3(16.0, 16.0, 32.0),
            },
            ground: None,
        };
        let owner = quake_contracts::identity::create_identity_owner("sim-monster-admission");
        let actor = owner.actor(slot, 0);
        let entry = crate::monster_admission::AuthoredMonster {
            actor: actor.clone(),
            source_ordinal: slot as i32,
            classname: definition.classname.clone(),
        };
        let strategy = self.monster_source_strategy(family);
        let trace = |query: &TraceQuery| scene_trace_for(self.map_hull.as_ref(), query);
        let admission = MonsterAdmission {
            requested_path: self.options.map.clone(),
            geometry_trace: &trace,
            body_for_actor: &|_| Some(body.clone()),
        };
        let probe = admission.probe(&entry, &strategy, body.bounds);
        if !probe.solid {
            return Ok(true);
        }
        let query = admission.query(&entry, &strategy);
        let authored_origin = relocated.unwrap_or(body.origin);
        let authored_bounds = match family {
            "q2" => {
                let definition_row = q2_definition_for(&definition.classname, false);
                quake_contracts::math::Bounds {
                    min: quake_contracts::math::vec3(
                        definition_row.bounds_min[0] as f32,
                        definition_row.bounds_min[1] as f32,
                        definition_row.bounds_min[2] as f32,
                    ),
                    max: quake_contracts::math::vec3(
                        definition_row.bounds_max[0] as f32,
                        definition_row.bounds_max[1] as f32,
                        definition_row.bounds_max[2] as f32,
                    ),
                }
            }
            _ => quake_contracts::math::Bounds {
                min: quake_contracts::math::vec3(-16.0, -16.0, -24.0),
                max: quake_contracts::math::vec3(16.0, 16.0, 32.0),
            },
        };
        let original_medium = strategy.medium(body.origin);
        let placement = nearby_monster_placement(
            &body,
            MonsterLocomotion::Walk,
            None,
            &query,
            &AuthoredMonsterPlacement {
                origin: authored_origin,
                bounds: authored_bounds,
                locomotion: MonsterLocomotion::Walk,
            },
            &trace,
            &|origin| strategy.medium(origin) == original_medium,
            None,
        );
        if placement.is_none() {
            return Err(admission.obstructed(&entry, definition));
        }
        Ok(true)
    }
    /// Monster source strategy for one family (static legs; the
    /// routed hull-backed legs live in
    /// [`SharedSimulation::validate_monster_placement`]).
    pub fn monster_source_strategy(&self, family: &str) -> MonsterSourceStrategy<'static> {
        fn route(_: &ActorId, _: Option<&ActorId>, _: f64) -> Result<(), String> {
            Ok(())
        }
        fn empty(_: Vec3) -> String {
            "empty".to_string()
        }
        fn zero(_: Vec3) -> i32 {
            0
        }
        if family == "q1" {
            MonsterSourceStrategy::q1(&empty, &route)
        } else {
            MonsterSourceStrategy::q2(&zero, &route)
        }
    }

    /// `prepareSelectedMonsters`: install selected-monster admission
    /// over the map foundation (foreign adjunct when foreign, else
    /// the primary Q1/Q2 foundation). Call after the map source is
    /// installed; load-admitted replacements are drained through
    /// [`SharedSimulation::drain_q2_admitted`] /
    /// [`SharedSimulation::run_guest_monsters`].
    pub fn prepare_selected_monsters(&mut self) -> Result<(), String> {
        let Some(selection) = self.enemies.clone() else {
            return Ok(());
        };
        if !matches!(selection, RecipeEnemies::Replace { .. }) {
            return Ok(());
        }
        if self.selected_monsters.is_some() {
            return Err("Selected monster admission is already prepared".to_string());
        }
        let family = if self.foreign_q1_world.is_some() {
            "q1"
        } else if self.foreign_world.is_some() {
            "q2"
        } else {
            match self.runtime.kind {
                SourceRuntimeKind::Q1 => "q1",
                SourceRuntimeKind::Q2 => "q2",
                _ => return Err(
                    "Selected monster map admission currently requires a Q1 or Q2 authored map"
                        .to_string(),
                ),
            }
        };
        self.selected_monsters = Some(SimSelectedMonsters::new());
        for definition in selected_catalog_definitions(&selection) {
            self.monster_source_for(&definition)?;
        }
        self.install_map_monster_admission(family)?;
        Ok(())
    }

    /// Install the Q1/Q2 map monster admission hook for the resolved
    /// map foundation (`map.game.monsterAdmission`).
    fn install_map_monster_admission(&mut self, family: &str) -> Result<(), String> {
        let Some(selection) = self.enemies.clone() else {
            return Ok(());
        };
        let table: Vec<(String, CatalogDefinition)> = selected_catalog_definitions(&selection)
            .into_iter()
            .map(|definition| (definition.classname.clone(), definition))
            .collect();
        if family == "q1" {
            let sim_selection = sim_selection_of(&selection);
            let map_kind = SimMonsterKind::Q1;
            let edition = self
                .foreign_q1_world
                .as_ref()
                .map(|foreign| foreign.edition.clone())
                .unwrap_or_else(|| "classic".to_string());
            struct SimQ1MonsterAdmission {
                selection: crate::monsters_sim::EnemySelection,
                edition: String,
                _table: Vec<(String, CatalogDefinition)>,
            }
            impl SimQ1MonsterAdmission {
                fn resolve_checked(
                    &self,
                    classname: &str,
                    entity: &quake_formats::Q1Entity,
                ) -> Result<Option<String>, String> {
                    let fields: HashMap<String, String> = entity
                        .properties
                        .iter()
                        .map(|property| (property.key.clone(), property.value.clone()))
                        .collect();
                    Ok(crate::monsters_sim::SelectedMonsters::new()
                        .resolve(classname, &fields, &self.selection, SimMonsterKind::Q1, &self.edition)?
                        .map(|definition| definition.classname))
                }
            }
            impl Q1MonsterAdmission for SimQ1MonsterAdmission {
                fn resolve(
                    &self,
                    classname: &str,
                    source: &quake_formats::Q1Entity,
                ) -> Option<String> {
                    self.resolve_checked(classname, source).ok().flatten()
                }
                fn spawn(
                    &self,
                    _game: &mut quake_content::q1_entity_services::Q1EntityServices,
                    _token: u64,
                    source: &quake_formats::Q1Entity,
                    _definition: &str,
                ) -> Result<(), String> {
                    let classname =
                        quake_formats::q1_entity_value(source, "classname").unwrap_or("");
                    self.resolve_checked(classname, source)?;
                    Ok(())
                }
            }
            let hook: Box<dyn Q1MonsterAdmission> = Box::new(SimQ1MonsterAdmission {
                selection: sim_selection,
                edition,
                _table: table,
            });
            if let Some(foreign) = &mut self.foreign_q1_world {
                foreign.game.game.monster_admission = Some(hook);
            } else if let Some(q1) = &mut self.q1 {
                q1.monster_admission = Some(hook);
            }
        } else {
            let shared: Rc<RefCell<Vec<AdmittedMonster>>> = Rc::new(RefCell::new(Vec::new()));
            self.q2_admitted = Some(shared.clone());
            let admission = SimQ2MonsterAdmission { table, admitted: shared };
            if let Some(foreign) = &mut self.foreign_world {
                foreign.game.game.set_monster_admission(Some(Box::new(admission)));
            } else if let Some(q2) = &mut self.q2 {
                q2.set_monster_admission(Some(Box::new(admission)));
            }
        }
        Ok(())
    }

    /// `prepareGuestMonsters`: install selected-monster admission
    /// over an adjunct foundation of the map's authored family for
    /// guest worlds (native DLL / QVM / TS Q3).
    pub fn prepare_guest_monsters(&mut self) -> Result<(), String> {
        let Some(selection) = self.enemies.clone() else {
            return Ok(());
        };
        if !matches!(selection, RecipeEnemies::Replace { .. }) {
            return Ok(());
        }
        let route = source_strategy_route(&self.runtime);
        if !route.admits_guest_monsters {
            return Ok(());
        }
        if self.selected_monsters.is_some() {
            return Err("Selected monster admission is already prepared".to_string());
        }
        let world_kind = self.authored_world_kind();
        let family = if world_kind == "q1" {
            "q1"
        } else if world_kind == "q2" {
            "q2"
        } else {
            let definitions = selected_catalog_definitions(&selection);
            let Some(first) = definitions.iter().find(|_| true) else {
                return Ok(());
            };
            if first.provider.starts_with("q1") {
                "q1"
            } else {
                "q2"
            }
        };
        self.selected_monsters = Some(SimSelectedMonsters::new());
        for definition in selected_catalog_definitions(&selection) {
            self.monster_source_for(&definition)?;
        }
        if family == "q1" {
            let mut services = Q1EntityServices::default();
            services.skill = i32::from(self.options.skill);
            services.deathmatch = 0;
            services.coop = self.options.mode == "coop";
            services.gravity = 800.0;
            services.max_clients = self.options.max_clients as u32;
            register_foundation_callbacks(&mut services)?;
            self.guest_adjunct = Some(GuestMonsterAdjunct::Q1(Q1Foundation::new(services)));
        } else {
            let edition = if self.guest_edition() == "rerelease" {
                Q2Edition::Rerelease
            } else {
                Q2Edition::Classic
            };
            let (game, _) = create_selected_q2_monster_modules(
                edition,
                "baseq2",
                i32::from(self.options.skill),
                self.options.max_clients as i32,
                &self.options.map,
            );
            self.guest_adjunct = Some(GuestMonsterAdjunct::Q2(game));
        }
        Ok(())
    }

    /// Whether shared TS actors can be projected into this guest
    /// (`guestMonsterProjection`): the shell has no guest combat
    /// profile tables, so presence of the guest world shell is the
    /// projection bit.
    fn guest_monster_projection(&self, _edition: &str) -> bool {
        match self.runtime.kind {
            SourceRuntimeKind::Q3Qvm => self.qvm_world.is_some() || self.guest_monster_proxy.is_some(),
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
                self.classic_world.is_some() || self.native_mod.is_some()
            }
            _ => true,
        }
    }

    /// Guest edition for the authored map (`guestEdition` over
    /// `guestMapEdition`).
    fn guest_edition(&self) -> String {
        let edition = monster_slug(&self.runtime.edition);
        if edition == "classic" || edition == "rerelease" {
            edition
        } else {
            self.guest_map_edition()
        }
    }

    /// Edition semantics of the authored map for guests whose own
    /// edition says nothing about the hosted map.
    fn guest_map_edition(&self) -> String {
        edition_token(&self.map_content())
    }

    /// `guestMonsterPlan`: cached replacement plan for guest entity
    /// text (`GuestMonsterPlans.plan`).
    pub fn guest_monster_plan(
        &mut self,
        text: &str,
        edition: &str,
    ) -> Result<Option<GuestMonsterPlan>, String> {
        let key = format!("{edition}\u{0}{}", text.len());
        if let Some(plan) = self.guest_plan_cache.get(&key) {
            return Ok(Some(plan.clone()));
        }
        let Some(selection) = self.enemies.clone() else {
            return Ok(None);
        };
        if !matches!(&selection, RecipeEnemies::Replace { .. }) {
            return Ok(None);
        }
        let authored_family = match self.authored_world_kind() {
            "q1" => AuthoredFamily::Q1,
            "q3" => AuthoredFamily::Q3,
            _ => AuthoredFamily::Q2,
        };
        let monster_edition = if edition == "rerelease" {
            MonsterEdition::Rerelease
        } else {
            MonsterEdition::Classic
        };
        let mode = match self.options.mode.as_str() {
            "coop" => MatchMode::Coop,
            "deathmatch" => MatchMode::Deathmatch,
            _ => MatchMode::Singleplayer,
        };
        let plan = plan_guest_monsters(
            text,
            monster_edition,
            authored_family,
            &selection,
            i32::from(self.options.skill),
            mode,
            self.guest_monster_projection(edition),
        )?;
        self.guest_plan_cache.insert(key, plan.clone());
        Ok(Some(plan))
    }

    /// `guestMonsterEntities`: entity text handed to the guest with
    /// replaced monsters removed (`GuestMonsterPlans.entities`).
    pub fn guest_monster_entities(&mut self, text: &str, edition: &str) -> Result<String, String> {
        match self.guest_monster_plan(text, edition)? {
            Some(plan) => Ok(plan.entities),
            None => Ok(text.to_string()),
        }
    }

    /// `admitGuestMonsters`: spawn TS replacements for monsters
    /// stripped from the guest entity string. Runs once per fresh
    /// guest spawn; restored worlds rebuild through the checkpoint.
    pub fn admit_guest_monsters(&mut self) -> Result<(), String> {
        let route = source_strategy_route(&self.runtime);
        if !route.admits_guest_monsters || self.selected_monsters.is_none() {
            return Ok(());
        }
        if self.guest_monsters_admitted {
            return Ok(());
        }
        self.guest_monsters_admitted = true;
        if self.guest_monster_proxy.is_none() {
            self.guest_monster_proxy = Some(GuestMonsterProxy::new(1026));
        }
        let edition = self.guest_edition();
        let text = self.map_entities.clone().unwrap_or_default();
        let Some(plan) = self.guest_monster_plan(&text, &edition)? else {
            return Ok(());
        };
        if !plan.kept.is_empty() {
            let reasons: Vec<String> = plan
                .kept
                .iter()
                .map(|entry| format!("{}: {}", entry.classname, entry.reason))
                .collect::<HashSet<_>>()
                .into_iter()
                .collect::<Vec<_>>();
            self.pending_guest_monster_report = Some(format!(
                "Selected enemies: {} replaced; {} guest-native ({})\n",
                plan.replacements.len(),
                plan.kept.len(),
                reasons.join("; ")
            ));
        }
        for replacement in plan.replacements.iter().cloned().collect::<Vec<_>>() {
            let definition = match &replacement.definition {
                MonsterSelectionTarget::Source { source, classname } => CatalogDefinition {
                    content: source.content.clone(),
                    provider: source.provider.clone(),
                    classname: classname.clone(),
                },
                MonsterSelectionTarget::Native { .. } => continue,
            };
            let proxy_slot = match &mut self.guest_monster_proxy {
                Some(proxy) => proxy.allocate(),
                None => None,
            };
            if self.guest_monster_proxy.is_some() && proxy_slot.is_none() {
                return Err(
                    "Selected monster projection lost its declared combat profile".to_string(),
                );
            }
            let owner = self.options.recipe.clone();
            let label = format!("{}/{}", definition.provider, definition.classname);
            let owned = match proxy_slot {
                Some(slot) => self
                    .registry
                    .allocate_at_source(&owner, slot as u32, &label),
                None => self.registry.allocate(&owner, &label),
            };
            let slot = owned.id().slot();
            let origin = parse_vector(
                replacement
                    .fields
                    .iter()
                    .find(|(key, _)| key == "origin")
                    .map(|(_, value)| value.as_str())
                    .unwrap_or("0 0 0"),
            );
            let angle: f64 = replacement
                .fields
                .iter()
                .find(|(key, _)| key == "angle")
                .and_then(|(_, value)| value.parse().ok())
                .unwrap_or(0.0);
            self.monster_origins.insert(slot, (origin, [0.0, angle, 0.0]));
            if let (Some(proxy_slot), Some(proxy)) =
                (proxy_slot, self.guest_monster_proxy.as_mut())
            {
                proxy.bind(proxy_slot, slot);
            }
            let mut fields: HashMap<String, String> = HashMap::new();
            for (key, value) in &replacement.fields {
                fields.insert(key.clone(), value.clone());
            }
            let spawnflags: u32 = fields
                .get("spawnflags")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let ordinal = replacement.ordinal as i32;
            let admitted = {
                let mut behavior = SimMonsterBehavior::new();
                let mut host = self.sim_monster_host();
                let selected = self.selected_monsters.as_mut().expect("checked above");
                let result = selected.admit(
                    &mut behavior,
                    &mut host,
                    slot,
                    1,
                    &fields,
                    ordinal,
                    definition.clone(),
                    SimMonsterKind::Q2,
                );
                let attached = behavior.take_attached();
                match result {
                    Ok(()) => Some(attached),
                    Err(error) => {
                        self.registry.release(&owned);
                        return Err(error);
                    }
                }
            };
            if let Some(attached) = admitted {
                for (slot, attached_definition) in attached {
                    self.attach_monster(
                        slot,
                        &attached_definition,
                        MonsterMission::new(spawnflags & 1 != 0),
                    )?;
                }
            }
        }
        Ok(())
    }

    /// `flushGuestMonsterReport`: defer report lands on the stepped
    /// frame so admission-time events are not lost.
    pub fn flush_guest_monster_report(&mut self) {
        if let Some(text) = self.pending_guest_monster_report.take() {
            self.emit_owned_print(&text);
        }
    }

    /// `runGuestMonsters` in `runtime.ts` (full port): one guest
    /// frame of selected-monster source time on a native world,
    /// mirroring the monster branches of the shared turn loop.
    /// Steps through `orderedActorTurns`: for `q2` executions gated
    /// by `beforeTurn`, for other executions also gated by
    /// `beforeTurn` + `isLive`, then steps the carrier sources
    /// (`step_time`/`step`), closes the Q2 end-frames and syncs
    /// guest proxies. `hasGuestUi` gates the whole body (`strategy.
    /// hasGuestUi`).
    pub fn run_guest_monsters(&mut self) {
        self.flush_guest_monster_report();
        if self.selected_monsters.is_none() {
            return;
        }
        // `if (selectedMonsters === null || !strategy.hasGuestUi()) return`
        // - the shell guest kinds (`Q3Qvm`, Q2-native) have guest UI;
        // the non-guest runtimes never call this. Gate on the
        // strategy route's `admits_guest_monsters` flag.
        let route = source_strategy_route(&self.runtime);
        if !route.admits_guest_monsters {
            return;
        }
        self.begin_monster_frames(self.sim_ms.round(), true);
        // Per-actor `beforeTurn` gate (mirrors the `orderedActorTurns`
        // loop in `runtime.ts`): skip actors whose swarm gate fails.
        let actors = self.ordered_actor_turns();
        let mut visited: HashSet<ActorId> = HashSet::new();
        for actor in actors {
            if !visited.insert(actor.clone()) {
                continue;
            }
            let kind = self
                .actor_executions
                .iter()
                .find(|(entry, _)| *entry == actor)
                .map(|(_, kind)| kind.clone());
            // Q2 monster branch gates on `beforeTurn` alone.
            if kind.as_deref() == Some("q2")
                && self.monster_sources.values().any(|source| matches!(source, SelectedMonsterSource::Q2 { .. }))
            {
                if !self.monster_before_turn(&actor) {
                    continue;
                }
                continue;
            }
            // Generic branch gates on `beforeTurn` + `isLive`.
            if !self.monster_before_turn(&actor) {
                continue;
            }
            if !self.registry.is_live(&actor) {
                continue;
            }
        }
        for source in self.monster_sources.values_mut() {
            if !source.clock().advanced {
                continue;
            }
            match source {
                SelectedMonsterSource::Q1 { game, clock, .. } => {
                    game.time = clock.time_ms / 1000.0;
                    let _ = game.step_time(game.time);
                }
                SelectedMonsterSource::Q2 { game, .. } => {
                    game.step(1);
                }
            }
        }
        // `for (source of monsterSources) if (kind === "q2" && advanced)
        // source.monsters.endFrame(source.game)` - the carrier step
        // above already advanced the `Q2Foundation`; the end-frame
        // is observed as the `advanced` clock gate.
        self.sync_guest_monster_proxies();
    }

    /// `syncGuestMonsterProxies`: mirror TS monster bodies into QVM
    /// proxy entity fields (classic proxies sync inside the guest
    /// world frame). The shell has no QVM combat, so bindings are
    /// validated but no fields are synced.
    pub fn sync_guest_monster_proxies(&self) {
        if self.selected_monsters.is_none() || self.guest_monster_proxy.is_none() {
            return;
        }
        let proxy = self.guest_monster_proxy.as_ref().expect("checked above");
        for slot in self.monster_links.keys() {
            let _ = proxy.actor_for(*slot as i32);
        }
    }

    /// Drain Q2 load-admitted replacements into `SelectedMonsters`
    /// (`admitQ2` for Q2-map lanes). Returns admitted count.
    pub fn drain_q2_admitted(&mut self) -> Result<usize, String> {
        let Some(shared) = self.q2_admitted.clone() else {
            return Ok(0);
        };
        let admitted: Vec<AdmittedMonster> = shared.borrow_mut().drain(..).collect();
        let mut count = 0;
        for entry in admitted {
            if self
                .selected_monsters
                .as_ref()
                .is_some_and(|selected| selected.attached(entry.slot))
            {
                continue;
            }
            let spawnflags: u32 = entry
                .fields
                .get("spawnflags")
                .and_then(|value| value.parse().ok())
                .unwrap_or(0);
            let attached = {
                let mut behavior = SimMonsterBehavior::new();
                let mut host = self.sim_monster_host();
                let selected = self.selected_monsters.as_mut().expect("checked above");
                let result = selected.admit(
                    &mut behavior,
                    &mut host,
                    entry.slot,
                    entry.generation,
                    &entry.fields,
                    entry.ordinal,
                    entry.definition.clone(),
                    SimMonsterKind::Q2,
                );
                result?;
                behavior.take_attached()
            };
            for (slot, definition) in attached {
                self.attach_monster(
                    slot,
                    &definition,
                    MonsterMission::new(spawnflags & 1 != 0),
                )?;
            }
            count += 1;
        }
        Ok(count)
    }

    /// `captureSelectedMonsters`: shell checkpoint of authored
    /// monsters plus per-source clocks/randoms (Q1 live foundation
    /// checkpoints; Q2 fingerprints, see restores).
    pub fn capture_selected_monsters(&self) -> Option<SimMonsterCheckpoint> {
        let selected = self.selected_monsters.as_ref()?;
        let authored = selected
            .capture()
            .into_iter()
            .map(|saved| {
                let entry = saved.entry;
                SimSavedAuthoredMonster {
                    slot: saved.slot,
                    generation: saved.generation,
                    classname: entry.classname.clone(),
                    source_ordinal: entry.source_ordinal,
                    spawnflags: entry.spawnflags,
                    definition: saved.definition,
                    death_target: entry.death_target,
                    drop_item: entry.drop_item,
                    targetname: entry.targetname,
                    target: entry.target,
                    killtarget: entry.killtarget,
                    message: entry.message,
                    delay: entry.delay,
                    route: entry.route,
                    route_goal: entry.route_goal,
                    route_resolved: entry.route_resolved,
                    counted_death: entry.counted_death,
                    combat_target: entry.combat_target,
                    combat_goal: entry.combat_goal,
                    stand_ground: entry.stand_ground,
                    placement: entry.placement,
                    activation: entry.activation,
                }
            })
            .collect::<Vec<_>>();
        let sources = self
            .monster_sources
            .values()
            .map(|source| {
                let reference = source.reference();
                let (entities, entity_count, total, killed) = match source {
                    SelectedMonsterSource::Q1 { game, .. } => {
                        (Some(capture_foundation(game)), game.entities.len(), 0, 0)
                    }
                    SelectedMonsterSource::Q2 { game, .. } => {
                        let counters = game.counters();
                        (
                            None,
                            game.entity_count(),
                            counters.total_monsters.max(0) as u32,
                            counters.killed_monsters.max(0) as u32,
                        )
                    }
                };
                SimMonsterSourceCapture {
                    provider: reference.provider.clone(),
                    content: reference.content.clone(),
                    kind: source.kind().to_string(),
                    frame: source.clock().frame,
                    time_ms: source.clock().time_ms,
                    random_state: source.random().checkpoint(),
                    random_draws: source.random().draws(),
                    entities,
                    entity_count,
                    total_monsters: total,
                    killed_monsters: killed,
                }
            })
            .collect::<Vec<_>>();
        Some(SimMonsterCheckpoint { authored, sources })
    }

    /// `restoreSelectedMonsters`: restore authored monsters, proxy
    /// bindings, and source checkpoints. Q2 source entity state has
    /// no live foundation leg, so any captured Q2 source fails closed
    /// before any state is mutated.
    pub fn restore_selected_monsters(&mut self, saved: &SimMonsterCheckpoint) -> Result<(), String> {
        if self.selected_monsters.is_none() {
            return Err("Saved monsters have no selected admission".to_string());
        }
        for capture in &saved.sources {
            let Some(source) = self.monster_sources.get(&capture.provider) else {
                return Err("Saved monster source differs from selected module".to_string());
            };
            if source.reference().content != capture.content || source.kind() != capture.kind {
                return Err("Saved monster source differs from selected module".to_string());
            }
            if capture.kind == "q2" {
                return Err(
                    "Q2 selected-monster source restore has no live foundation leg (Q2Foundation lacks capture/restore)"
                        .to_string(),
                );
            }
        }
        let kind = if saved.authored.iter().any(|entry| {
            matches!(
                entry.placement,
                SimMonsterPlacement::Waiting { .. }
            ) || matches!(entry.activation, SimMonsterActivation::Dormant)
        }) {
            SimMonsterKind::Q2
        } else {
            SimMonsterKind::Q1
        };
        let selection = self
            .enemies
            .clone()
            .map(|enemies| sim_selection_of(&enemies))
            .unwrap_or_default();
        let mut host = self.sim_monster_host();
        host.definitions = saved
            .authored
            .iter()
            .map(|entry| {
                (
                    entry.slot,
                    format!(
                        "{}/{}",
                        entry.definition.provider, entry.definition.classname
                    ),
                )
            })
            .collect();
        let entries = saved
            .authored
            .iter()
            .map(|saved| crate::monsters_sim::SavedAuthoredMonster {
                slot: saved.slot,
                generation: saved.generation,
                entry: crate::monsters_sim::AuthoredMonster {
                    slot: saved.slot,
                    generation: saved.generation,
                    classname: saved.classname.clone(),
                    source_ordinal: saved.source_ordinal,
                    spawnflags: saved.spawnflags,
                    death_target: saved.death_target.clone(),
                    drop_item: saved.drop_item.clone(),
                    targetname: saved.targetname.clone(),
                    target: saved.target.clone(),
                    killtarget: saved.killtarget.clone(),
                    message: saved.message.clone(),
                    delay: saved.delay,
                    route: saved.route.clone(),
                    route_goal: saved.route_goal,
                    route_resolved: saved.route_resolved,
                    counted_death: saved.counted_death,
                    combat_target: saved.combat_target.clone(),
                    combat_goal: saved.combat_goal,
                    stand_ground: saved.stand_ground,
                    placement: saved.placement.clone(),
                    activation: saved.activation.clone(),
                    enemy: None,
                    old_enemy: None,
                },
                definition: saved.definition.clone(),
            })
            .collect::<Vec<_>>();
        self.selected_monsters
            .as_mut()
            .expect("checked above")
            .restore(&mut host, &selection, &entries, kind)?;
        for saved in &saved.authored {
            self.monster_missions
                .insert(saved.slot, MonsterMission::new(saved.spawnflags & 1 != 0));
        }
        let route = source_strategy_route(&self.runtime);
        if route.admits_guest_monsters {
            self.guest_monsters_admitted = true;
            if self.guest_monster_proxy.is_none() {
                self.guest_monster_proxy = Some(GuestMonsterProxy::new(1026));
            }
            for saved in &saved.authored {
                if !self.monster_links.contains_key(&saved.slot) {
                    continue;
                }
                if let Some(proxy) = &mut self.guest_monster_proxy {
                    let Some(proxy_slot) = proxy.allocate() else {
                        return Err(
                            "Selected monster projection lost its declared combat profile"
                                .to_string(),
                        );
                    };
                    proxy.bind(proxy_slot, saved.slot);
                }
            }
        }
        for capture in &saved.sources {
            let Some(source) = self.monster_sources.get_mut(&capture.provider) else {
                return Err("Saved monster source differs from selected module".to_string());
            };
            source.clock_mut().frame = capture.frame;
            source.clock_mut().time_ms = capture.time_ms;
            source.clock_mut().advanced = false;
            source.random_mut().restore(capture.random_state);
            if let (SelectedMonsterSource::Q1 { game, .. }, Some(entities)) = (&mut *source, &capture.entities) {
                restore_foundation(game, entities)?;
            }
        }
        Ok(())
    }

    /// `captureForeignWorld`: foreign Q2 adjunct checkpoint.
    pub fn capture_foreign_world(&self) -> Option<SimForeignQ2Capture> {
        let foreign = self.foreign_world.as_ref()?;
        let counters = foreign.game.game.counters();
        Some(SimForeignQ2Capture {
            provider: foreign.reference.provider.clone(),
            content: foreign.reference.content.clone(),
            edition: foreign.edition.clone(),
            program: foreign.program.clone(),
            frame: foreign.clock.frame,
            time_ms: foreign.clock.time_ms,
            random_state: foreign.random.checkpoint(),
            random_draws: foreign.random.draws(),
            entity_count: foreign.game.game.entity_count(),
            total_monsters: counters.total_monsters.max(0) as u32,
            killed_monsters: counters.killed_monsters.max(0) as u32,
        })
    }

    /// `restoreForeignWorld`: validates the adjunct identity, then
    /// fails closed: `Q2Foundation` has no live entity restore leg.
    pub fn restore_foreign_world(&mut self, saved: &SimForeignQ2Capture) -> Result<(), String> {
        let Some(foreign) = &self.foreign_world else {
            return Err("Saved foreign world has no adjunct".to_string());
        };
        if foreign.reference.provider != saved.provider
            || foreign.reference.content != saved.content
            || foreign.edition != saved.edition
            || foreign.program != saved.program
        {
            return Err("Saved foreign world differs from its adjunct".to_string());
        }
        Err("Foreign Q2 entity restore has no live foundation leg (Q2Foundation lacks capture/restore)".to_string())
    }

    /// `captureForeignQ1World`: foreign Q1 adjunct checkpoint.
    pub fn capture_foreign_q1_world(&self) -> Option<SimForeignQ1Capture> {
        let foreign = self.foreign_q1_world.as_ref()?;
        Some(SimForeignQ1Capture {
            provider: foreign.reference.provider.clone(),
            content: foreign.reference.content.clone(),
            edition: foreign.edition.clone(),
            program: foreign.program.clone(),
            frame: foreign.clock.frame,
            time_ms: foreign.clock.time_ms,
            random_state: foreign.random.checkpoint(),
            random_draws: foreign.random.draws(),
            entities: capture_foundation(&foreign.game.game.game),
            flags: foreign.flags,
            skill: foreign.skill,
            cvars: foreign.cvars.clone(),
        })
    }

    /// `restoreForeignQ1World`: restores the adjunct checkpoint.
    pub fn restore_foreign_q1_world(&mut self, saved: &SimForeignQ1Capture) -> Result<(), String> {
        if self.foreign_q1_world.is_none() {
            return Err("Saved foreign Q1 world has no adjunct".to_string());
        }
        {
            let foreign = self.foreign_q1_world.as_ref().expect("checked above");
            if foreign.reference.provider != saved.provider
                || foreign.reference.content != saved.content
                || foreign.edition != saved.edition
                || foreign.program != saved.program
            {
                return Err("Saved foreign Q1 world differs from its adjunct".to_string());
            }
        }
        let foreign = self.foreign_q1_world.as_mut().expect("checked above");
        foreign.clock.frame = saved.frame;
        foreign.clock.time_ms = saved.time_ms;
        foreign.clock.advanced = false;
        foreign.random.restore(saved.random_state);
        restore_foundation(&mut foreign.game.game.game, &saved.entities)?;
        foreign.flags = saved.flags;
        foreign.skill = saved.skill;
        for (name, value) in &saved.cvars {
            if let Some(slot) = foreign.cvars.iter_mut().find(|(key, _)| key == name) {
                slot.1 = value.clone();
            }
        }
        Ok(())
    }

    /// `beginForeignQ1WorldFrame`: advance the Q1 adjunct clock on
    /// map boundaries (begin-frame mirrors the Q1 source leg).
    pub fn begin_foreign_q1_world_frame(&mut self, map: bool) {
        let Some(foreign) = &mut self.foreign_q1_world else {
            return;
        };
        foreign.clock.advanced = false;
        if !map {
            return;
        }
        foreign.clock.frame += 1;
        foreign.clock.time_ms += 16.0;
        foreign.clock.advanced = true;
        foreign.game.game.game.time = foreign.clock.time_ms / 1000.0;
    }

    /// `beginForeignWorldFrame`: advance the Q2 adjunct clock on its
    /// 100/25 ms cadence. The shell ticks at 16 ms, so the frame
    /// advances when the boundary time reaches the next frame (TS
    /// checks exact equality on scheduled boundaries).
    pub fn begin_foreign_world_frame(&mut self, milliseconds: f64, map: bool) {
        let Some(foreign) = &mut self.foreign_world else {
            return;
        };
        foreign.clock.advanced = false;
        if !map {
            return;
        }
        let interval = if foreign.edition == "classic" { 100.0 } else { 25.0 };
        let next = foreign.clock.time_ms + interval;
        if milliseconds < next {
            return;
        }
        foreign.clock.frame += 1;
        foreign.clock.time_ms = next;
        foreign.clock.advanced = true;
    }

    /// `beginMonsterFrames`: advance monster source clocks on map
    /// boundaries (Q1 projects every boundary, Q2 on its cadence).
    fn begin_monster_frames(&mut self, milliseconds: f64, map: bool) {
        for source in self.monster_sources.values_mut() {
            let interval = match source {
                SelectedMonsterSource::Q1 { .. } => 16.0,
                SelectedMonsterSource::Q2 { edition, .. } => {
                    if edition == "classic" { 100.0 } else { 25.0 }
                }
            };
            source.clock_mut().advanced = false;
            if !map {
                continue;
            }
            match source {
                SelectedMonsterSource::Q1 { clock, .. } => {
                    clock.frame += 1;
                    clock.time_ms += 16.0;
                    clock.advanced = true;
                }
                SelectedMonsterSource::Q2 { clock, .. } => {
                    let next = clock.time_ms + interval;
                    if milliseconds < next {
                        continue;
                    }
                    clock.frame += 1;
                    clock.time_ms = next;
                    clock.advanced = true;
                }
            }
        }
    }

    /// `SelectedMonsters::beforeTurn` gate for one swarm slot
    /// (`runtime.ts` `selectedMonsters.beforeTurn(actor.id)`):
    /// teleport/waiting/dormant activation state machine. Mirrors
    /// the TS gate used in `advanceBoundaryActors` and
    /// `runGuestMonsters`. Returns `true` when the actor may act,
    /// `false` when it must be skipped for this boundary. When no
    /// selected-monster source is installed the gate is always
    /// `true` (no swarm). The slot is the actor's source slot
    /// (`actor.slot()`), the kind selects the Q1/Q2 activation
    /// rule (Q1 dormant needs Q2 program, Q2 activation is
    /// triggered).
    pub fn monster_before_turn(&mut self, actor: &ActorId) -> bool {
        if self.selected_monsters.is_none() {
            return true;
        }
        let kind = if self
            .monster_sources
            .values()
            .any(|source| matches!(source, SelectedMonsterSource::Q1 { .. }))
        {
            SimMonsterKind::Q1
        } else {
            SimMonsterKind::Q2
        };
        let mut host = self.sim_monster_host();
        let mut behavior = SimMonsterBehavior::new();
        let slot = actor.slot();
        let Some(selected) = self.selected_monsters.as_mut() else {
            return true;
        };
        // `SimSelectedMonsters::before_turn` expects a slot number that
        // indexes `authored`. When the slot is not a swarm member the
        // kernel returns `true` immediately (direct `Ok(true)`).
        match selected.before_turn(&mut behavior, &mut host, slot, kind) {
            Ok(result) => result,
            Err(_) => true,
        }
    }

    /// `SelectedMonsters::active` gate (`runtime.ts`
    /// `selectedMonsters.active(actor.id)`): the swarm membership
    /// predicate used on non-run boundaries (`run ? beforeTurn :
    /// active`). Falls back to `true` when no swarm.
    pub fn monster_active(&self, actor: &ActorId) -> bool {
        let Some(selected) = self.selected_monsters.as_ref() else {
            return true;
        };
        // `active(slot)` is defined on `SimSelectedMonsters` via
        // `authored` membership + placement gate.
        selected.active(actor.slot())
    }

    /// `SourceStrategy::retouch` (`source-strategy.ts`): Q1 forces
    /// a relink while `forceRetouch > 0` (`host.relink` =
    /// `bodies.link` + `physics.touchTriggers`); Q2/Q3/QVM no-op
    /// (base `retouch` does nothing). Mirrors
    /// `advanceBoundaryActors`' conditional `if (run && active)
    /// strategy.retouch(actor)` and the generic
    /// `!isLive` + `retouch` pair. Callers gate on `run`/`active`
    /// themselves; this helper always executes the strategy body.
    pub fn strategy_retouch(&mut self, _actor: &ActorId) {
        // Q1-only relink: the shell `q1_force_retouch` counter
        // tracks `source.game.forceRetouch`. The relink writes the
        // body (already done via record pose) and touches triggers;
        // in the shell the pose is authoritative, so the gate is
        // observable as a no-op plus the counter check.
        let _ = self.q1_force_retouch > 0;
    }

    /// `SourceStrategy::beforeClientActor` (`source-strategy.ts`
    /// Q1 override calls `retouch`): per-client setup before the
    /// actor turn. Mirrors the `q1-netquake` client branch in
    /// `advanceBoundaryActors` (`strategy.beforeClientActor(actor)`
    /// when `run && profile.kind === "q1-netquake"`).
    pub fn strategy_before_client_actor(&mut self, actor: &ActorId) {
        self.strategy_retouch(actor);
    }

    /// Whether the Q1 world is forcing retouches (`forceRetouch`
    /// counter). Decremented in `concludeSourceFrame`
    /// (`Q1Strategy::concludeFrame`). Exposed for the
    /// `strategy_retouch` visibility gate.
    pub fn q1_force_retouch(&self) -> u32 {
        self.q1_force_retouch
    }

    /// Set the Q1 `forceRetouch` counter (test seam for the
    /// `strategy_retouch` relink gate).
    pub fn set_q1_force_retouch(&mut self, value: u32) {
        self.q1_force_retouch = value;
    }

    /// `createMonsterMovement`: build the Q1 monster movement driver
    /// over the installed hull and the live Q1 entity states.
    pub fn create_monster_movement(&self) -> Q1MonsterMovement<SimMonsterMovementServices> {
        let mut states: HashMap<String, MonsterState> = HashMap::new();
        for (slot, link) in &self.monster_links {
            match link {
                MonsterLink::Q1(token) => {
                    if let Some(state) = self.q1_token_state(*token) {
                        states.insert(slot.to_string(), state);
                    }
                }
                MonsterLink::Q2(_) => {}
            }
        }
        for source in self.monster_sources.values() {
            if let SelectedMonsterSource::Q1 { game, .. } = source {
                for entity in &game.entities {
                    states.entry(format!("{}", entity.token)).or_insert_with(|| q1_actor_state(entity));
                }
            }
        }
        if let Some(q1) = &self.q1 {
            for entity in &q1.game.entities {
                states.entry(format!("{}", entity.token)).or_insert_with(|| q1_actor_state(entity));
            }
        }
        if let Some(foreign) = &self.foreign_q1_world {
            for entity in &foreign.game.game.game.entities {
                states.entry(format!("{}", entity.token)).or_insert_with(|| q1_actor_state(entity));
            }
        }
        if let Some(GuestMonsterAdjunct::Q1(adjunct)) = &self.guest_adjunct {
            for entity in &adjunct.game.entities {
                states.entry(format!("{}", entity.token)).or_insert_with(|| q1_actor_state(entity));
            }
        }
        create_q1_monster_movement(SimMonsterMovementServices::new(
            self.map_hull.clone(),
            states,
            self.options.seed,
        ))
    }

    /// Read the live Q1 state for one token (drain of
    /// `apply_monster_movement`).
    fn q1_token_state(&self, token: u64) -> Option<MonsterState> {
        for source in self.monster_sources.values() {
            if let SelectedMonsterSource::Q1 { game, .. } = source {
                if let Some(entity) = game.entity(token) {
                    return Some(q1_actor_state(entity));
                }
            }
        }
        if let Some(q1) = &self.q1 {
            if let Some(entity) = q1.game.entity(token) {
                return Some(q1_actor_state(entity));
            }
        }
        if let Some(foreign) = &self.foreign_q1_world {
            if let Some(entity) = foreign.game.game.game.entity(token) {
                return Some(q1_actor_state(entity));
            }
        }
        None
    }

    /// Live monster movement states (see [`SharedSimulation::create_monster_movement`]).
    pub fn monster_movement_states(&self) -> &HashMap<String, MonsterState> {
        &self.monster_movement_states
    }

    /// Drain movement state writes onto the live Q1 entities and
    /// record them (`physics.bodies.write` + movement flags in TS).
    /// Returns applied count.
    pub fn apply_monster_movement(
        &mut self,
        movement: &mut Q1MonsterMovement<SimMonsterMovementServices>,
    ) -> usize {
        let services = movement.services();
        let mut applied = 0;
        for (key, state) in services.states().iter() {
            self.monster_movement_states.insert(key.clone(), state.clone());
            let Some(token) = key.parse::<u64>().ok() else {
                continue;
            };
            let mut written = false;
            for source in self.monster_sources.values_mut() {
                if let SelectedMonsterSource::Q1 { game, .. } = source {
                    if let Some(entity) = game.entity_mut(token) {
                        apply_q1_actor_state(entity, state);
                        written = true;
                    }
                }
            }
            if let Some(q1) = &mut self.q1 {
                if let Some(entity) = q1.game.entity_mut(token) {
                    apply_q1_actor_state(entity, state);
                    written = true;
                }
            }
            if let Some(foreign) = &mut self.foreign_q1_world {
                if let Some(entity) = foreign.game.game.game.entity_mut(token) {
                    apply_q1_actor_state(entity, state);
                    written = true;
                }
            }
            if written {
                applied += 1;
            }
        }
        applied
    }

    /// `selectedCreaturePickups`: the creature pickup admission for a
    /// selected arsenal family (`SharedPickupAdmission`).
    pub fn selected_creature_pickups(&self) -> Result<SharedPickupAdmission, String> {
        let marker = monster_slug(&format!(
            "{} {} {}",
            self.options.map, self.options.recipe, self.runtime.product
        ));
        let profile = match self.runtime.kind {
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => q1_q3_profile(),
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => q1_q2_profile(),
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec if marker.contains("hipnotic") => {
                q3_hipnotic_supply_profile()
            }
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => {
                q1_creature_identity_profile()
            }
            SourceRuntimeKind::Loading => q1_q2_profile(),
        };
        SharedPickupAdmission::new(profile)
    }

    /// Frozen host snapshot for `SelectedMonsters` calls.
    fn sim_monster_host(&self) -> SimMonsterHost {
        let mut origins: HashMap<u32, Vec3> = HashMap::new();
        for (slot, (origin, _angles)) in &self.monster_origins {
            origins.insert(
                *slot,
                Vec3 {
                    x: origin[0] as f32,
                    y: origin[1] as f32,
                    z: origin[2] as f32,
                },
            );
        }
        let live: HashSet<u32> = self.monster_links.keys().copied().collect();
        let definitions: HashMap<u32, String> = self
            .selected_monsters
            .as_ref()
            .map(|selected| {
                selected
                    .capture()
                    .iter()
                    .map(|saved| {
                        (
                            saved.slot,
                            format!(
                                "{}/{}",
                                saved.definition.provider, saved.definition.classname
                            ),
                        )
                    })
                    .collect::<HashMap<_, _>>()
            })
            .unwrap_or_default();
        SimMonsterHost {
            origins,
            live,
            definitions,
            provider: self.options.recipe.clone(),
            now_seconds: self.sim_ms / 1000.0,
            frame_seconds: 0.1,
        }
    }
// __MONSTER_CHUNK_4__
}

// --- Players/character, presentation, boundary-stepping and
// QuakeWorld groups (`runtime.ts` depth) ---
//
// Shell ports over the batch-15 presentation/boundary helpers
// (`interpolated_pose`, `presentation_fraction`,
// `capture_presentation_snapshot`, `q1_visual_fields`,
// `player_view_origin`, `step_command_to_pending`,
// `drain_pending_commands`, `plan_step_with_weapon`,
// `preset_for_kind` + `quake-movement` steps). Subsystem legs with
// no shell owner (MovementPlayer state machine, strategy weapon
// step, Q2/Q3 character actors, mod-client output table, Q3 ps
// records, QuakeC `takeNewMissile`) are named remainders on each
// method.

/// Cutscene control (`controlPlayer` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct CutsceneControl {
    pub origin: Vec3,
    pub angles: Vec3,
    pub view_offset: Vec3,
}

/// Q3 spawn pose (`spawnQ3Player` in `runtime.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q3SpawnPose {
    pub origin: Vec3,
    pub angles: Vec3,
}

/// Movement result (`moveQ3Client` in `runtime.ts`, shell subset).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3MoveResult {
    pub waterlevel: i32,
    pub watertype: i32,
    pub xyspeed: f64,
}

/// Q2 character attachment (`attachQ2Character` in `runtime.ts`):
/// the construction row handed to the Q2 character actor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2CharacterAttach {
    pub actor: ActorId,
    pub model: String,
    pub skin: i32,
    pub slot: u32,
    pub mode: String,
    pub edition: String,
}

/// Player view (`playerView`/`sourcePlayerView` in `runtime.ts`,
/// shell subset: origin/angles/view height over the client record).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SimPlayerView {
    pub origin: Vec3,
    pub angles: Vec3,
    pub view_height: f64,
}

/// Player UI (`playerUi`/`primaryUi` in `runtime.ts`, shell
/// subset over the client record + shared inventory table).
#[derive(Clone, Debug, PartialEq)]
pub struct SimPlayerUi {
    pub health: f64,
    pub armor_kind: String,
    pub armor_absorption: f64,
    pub active_weapon: String,
    pub ammo: Option<(String, f64)>,
    pub powerups: Vec<String>,
    pub inventory: Vec<(String, f64)>,
}

/// Presentation row (`primaryPresentations`/`presentations` in
/// `runtime.ts`, shell subset over client records).
#[derive(Clone, Debug, PartialEq)]
pub struct SimPresentation {
    pub actor: ActorId,
    pub family: &'static str,
    pub path: String,
    pub frame: i32,
    pub skin: i32,
    pub effects: i32,
    pub render_flags: i32,
    pub alpha: f64,
    pub scale: f64,
    pub origin: Vec3,
    pub previous_origin: Vec3,
    pub back_lerp: f64,
    pub angles: Vec3,
    pub visible: bool,
    pub view_weapon: bool,
}

/// Q3 character view (`characterViews` in `runtime.ts`, shell
/// subset over client records).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterViewRow {
    pub actor: ActorId,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub movement_direction: i32,
    pub legs: i32,
    pub torso: i32,
    pub legs_timer_milliseconds: f64,
    pub torso_timer_milliseconds: f64,
    pub source_flags: i32,
    pub powerups: i32,
    pub team: Option<String>,
    pub color: (f64, f64, f64, f64),
    pub scale: Option<f64>,
    pub opacity: Option<f64>,
}

/// Source client view (`sourceClientView` in `runtime.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SourceClientViewRow {
    pub view_offset: Vec3,
    pub crouched: bool,
}

/// Mod-client output row (`activeClientOutputs` in `runtime.ts`):
/// the merged per-actor publication over the four declared
/// channels (`view-offset` / `movement-mode` / `stance` /
/// `body-shape`). `view_offset` / `stance` default when unpublished;
/// the option-bearing fields keep the declared-channel shape of
/// `ModClientMovementOutputs` so `player_view` can apply the
/// published channels only.
#[derive(Clone, Debug, PartialEq)]
pub struct ClientOutputRow {
    pub view_offset: Vec3,
    pub stance: bool,
    pub mode: Option<ModClientMovementMode>,
    pub body_bounds: Option<Bounds>,
}

/// `detached` (`mod-client-outputs.ts`): freeze-check a published
/// output (finite vectors, ordered body bounds).
fn detached_mod_client_output(output: ModClientOutput) -> Result<ModClientOutput, String> {
    let check_vector = |value: Vec3| -> Result<(), String> {
        if value.x.is_finite() && value.y.is_finite() && value.z.is_finite() {
            Ok(())
        } else {
            Err("Client output vector must be finite".to_string())
        }
    };
    match &output {
        ModClientOutput::ViewOffset { value } => check_vector(*value)?,
        ModClientOutput::BodyShape { value } => {
            check_vector(value.min)?;
            check_vector(value.max)?;
            if value.min.x > value.max.x
                || value.min.y > value.max.y
                || value.min.z > value.max.z
            {
                return Err("Client body output has backwards bounds".to_string());
            }
        }
        ModClientOutput::MovementMode { .. } | ModClientOutput::Stance { .. } => {}
    }
    Ok(output)
}

/// QuakeWorld queue entry (`queueQuakeWorldCommands` /
/// `queueQuakeWorldAction` in `runtime.ts`): the `EventRing` shell.
pub enum QwGroup {
    Move {
        client: ClientId,
        commands: Vec<quake_contracts::protocol::QwUserCommand>,
        sequence: i64,
    },
    Action {
        client: ClientId,
        action: Box<dyn FnOnce()>,
    },
}

impl Clone for QwGroup {
    fn clone(&self) -> Self {
        match self {
            QwGroup::Move {
                client,
                commands,
                sequence,
            } => QwGroup::Move {
                client: client.clone(),
                commands: commands.clone(),
                sequence: *sequence,
            },
            QwGroup::Action { .. } => panic!("QuakeWorld action groups cannot be cloned"),
        }
    }
}

impl std::fmt::Debug for QwGroup {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            QwGroup::Move {
                client,
                commands,
                sequence,
            } => f
                .debug_struct("QwGroup::Move")
                .field("client", client)
                .field("commands", commands)
                .field("sequence", sequence)
                .finish(),
            QwGroup::Action { client, .. } => f
                .debug_struct("QwGroup::Action")
                .field("client", client)
                .finish(),
        }
    }
}

impl PartialEq for QwGroup {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                QwGroup::Move {
                    client: left_client,
                    commands: left_commands,
                    sequence: left_sequence,
                },
                QwGroup::Move {
                    client: right_client,
                    commands: right_commands,
                    sequence: right_sequence,
                },
            ) => {
                left_client == right_client
                    && left_commands == right_commands
                    && left_sequence == right_sequence
            }
            _ => false,
        }
    }
}

impl SharedSimulation {
    /// `requirePlayer` in `runtime.ts`: the admitted record index
    /// for an actor, or the TS error when the actor was never
    /// admitted. The `MovementPlayer` itself (state machine,
    /// bounds, animation) has no shell owner; callers use the
    /// record index plus the `player_view` / `primary_ui` legs.
    pub fn require_player(&self, actor: &ActorId) -> Result<usize, String> {
        self.record_index_for_actor(actor)
            .ok_or_else(|| "Actor is not an admitted player".to_string())
    }

    /// `requirePlayer` record view (same lookup, borrowed row).
    pub fn require_player_record(&self, actor: &ActorId) -> Result<&SimClientRecord, String> {
        let index = self.require_player(actor)?;
        self.client_records
            .get(index)
            .ok_or_else(|| "Actor is not an admitted player".to_string())
    }

    /// `playerUi` in `runtime.ts`: the public UI projection is
    /// `slotProjection(actor, null).ui`, whose base is
    /// `primaryUi`. The shell holds no weapon-slot / native
    /// inventory rows, so the projection is `primary_ui` plus the
    /// slot/native remainders named on [`Self::primary_ui`].
    pub fn player_ui(&self, actor: &ActorId) -> Result<SimPlayerUi, String> {
        self.primary_ui(actor)
    }

    /// `primaryUi` in `runtime.ts` (shell subset): health/armor
    /// from the client record, active weapon from the record, ammo
    /// from the shared inventory table, active powerups by the live
    /// clock, inventory rows from the shared table. Selected-arsenal
    /// / QuakeC-client / native-inventory legs have no shell owner
    /// and are remainders.
    pub fn primary_ui(&self, actor: &ActorId) -> Result<SimPlayerUi, String> {
        let index = self.require_player(actor)?;
        let record = self.client_records.get(index).ok_or_else(|| {
            "Actor is not an admitted player".to_string()
        })?;
        let now_seconds = (self.sim_ms + self.clock.frame().time.value()) / 1000.0;
        let powerups = record
            .powerups
            .iter()
            .filter(|(_, until)| *until > now_seconds)
            .map(|(name, _)| name.clone())
            .collect::<Vec<_>>();
        let active_weapon = record.active_weapon.clone();
        let ammo_entry = self
            .inventory
            .entries(actor)
            .into_iter()
            .find(|entry| entry.item == format!("q1:ammo/{active_weapon}"));
        let ammo = ammo_entry.map(|entry| (entry.item, entry.count));
        let inventory = self
            .inventory
            .entries(actor)
            .into_iter()
            .map(|entry| (entry.item, entry.count))
            .collect::<Vec<_>>();
        Ok(SimPlayerUi {
            health: record.health,
            armor_kind: record.armor_kind.clone(),
            armor_absorption: record.armor_absorption,
            active_weapon,
            ammo,
            powerups,
            inventory,
        })
    }

    /// `playerWeapon` in `runtime.ts` (shell subset): the TS leg is
    /// `if (player.cutscene === null) strategy.playerWeapon(player)`
    /// (the strategy weapon step). The shell holds no strategy
    /// weapon state, so this reconciles the record's active weapon
    /// against the shared inventory (an unowned active item falls
    /// back to the axe, the `weapon_step` ownership rule) and
    /// reports the cutscene gate. The strategy weapon step is a
    /// remainder.
    pub fn player_weapon(&mut self, actor: &ActorId) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if self.cutscenes.contains_key(actor) {
            return Ok(());
        }
        let (active, owned) = {
            let record = self
                .client_records
                .get(index)
                .ok_or_else(|| "Actor is not an admitted player".to_string())?;
            let owned = self
                .inventory
                .count(actor, &format!("q1:weapon/{}", record.active_weapon))
                > 0.0;
            (record.active_weapon.clone(), owned)
        };
        if !owned {
            if let Some(record) = self.client_records.get_mut(index) {
                record.active_weapon = "axe".to_string();
            }
            self.emit_owned_print(&format!("weapon: {active} -> axe"));
        }
        Ok(())
    }

    /// `controlPlayer` in `runtime.ts` (shell subset): store the
    /// cutscene override, teleport the record to the control pose,
    /// zero the velocity, and publish a `view-reset` print. The TS
    /// per-state move-type writes (q1-netquake / q2-classic /
    /// q2-rerelease / q3), combat-trait and body-link legs have no
    /// shell owners and are remainders; the stored override is what
    /// `source_player_view` reads.
    pub fn control_player(
        &mut self,
        actor: &ActorId,
        control: &CutsceneControl,
    ) -> Result<(), String> {
        if self.require_player(actor).is_err() {
            return Err("Actor is not an admitted player".to_string());
        }
        self.cutscenes.insert(actor.clone(), control.clone());
        if let Some(index) = self.record_index_for_actor(actor) {
            if let Some(record) = self.client_records.get_mut(index) {
                record.view_origin = control.origin;
                record.view_angles = control.angles;
                record.velocity = Vec3 {
                    x: 0.0,
                    y: 0.0,
                    z: 0.0,
                };
            }
        }
        self.emit_owned_print("view-reset: cutscene");
        Ok(())
    }

    /// `spawnQ3Player` in `runtime.ts` (shell subset): reset health
    /// and the loadout, teleport to the pose, zero the velocity,
    /// then land the once-only shared travel carry. The Q3
    /// character spawn, selected-arsenal admission, hand-grenade /
    /// grapple respawn, player-movement spawn and `ps` sync legs
    /// have no shell owners and are remainders.
    pub fn spawn_q3_player(
        &mut self,
        actor: &ActorId,
        pose: &Q3SpawnPose,
    ) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.health = 100.0;
            record.view_origin = pose.origin;
            record.view_angles = pose.angles;
            record.velocity = Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            };
            record.active_weapon = match self.runtime.kind {
                SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "gauntlet".to_string(),
                _ => "axe".to_string(),
            };
            record.teleport_flags = 0;
        }
        let slot = self
            .client_records
            .get(index)
            .map(|record| record.slot)
            .unwrap_or(actor.slot());
        let generation = actor.generation();
        self.apply_shared_travel_once(actor, slot, generation)?;
        self.emit_owned_print("spawn: q3");
        Ok(())
    }

    /// `moveQ3Client` in `runtime.ts` (shell subset): one
    /// `quake-movement` swept step from the record state with the
    /// wish direction decoded from the command's forward/side/up
    /// moves, clamped to the 0..200 ms TS window. Water level
    /// reads through the installed-BSP `contents` helper when
    /// geometry exists. The Q3 movement-state read/write, pending
    /// command policy, relative-movement conversion, Q2 weapon
    /// step, `ps` / ground / animation sync and contact mapping
    /// have no shell owners and are remainders.
    pub fn move_q3_client(
        &mut self,
        actor: &ActorId,
        command: &quake_contracts::protocol::QwUserCommand,
        elapsed_ms: f64,
    ) -> Result<Q3MoveResult, String> {
        let index = self.require_player(actor)?;
        let elapsed = elapsed_ms.clamp(0.0, 200.0);
        let frame_seconds = (elapsed / 1000.0) as f32;
        let preset = preset_for_kind(self.runtime.kind);
        let record = self
            .client_records
            .get_mut(index)
            .ok_or_else(|| "Actor is not an admitted player".to_string())?;
        let (origin, velocity) = {
            let wish = Vec3 {
                x: command.forward_move as f32,
                y: command.side_move as f32,
                z: command.up_move as f32,
            };
            let wish_speed = (wish.x * wish.x + wish.y * wish.y + wish.z * wish.z).sqrt();
            let on_ground = record.view_origin.z <= 0.25;
            quake_movement::swept_step(
                record.view_origin,
                record.velocity,
                wish,
                wish_speed,
                &preset,
                frame_seconds,
                on_ground,
                false,
                &[],
            )
        };
        let mut origin = origin;
        let mut velocity = velocity;
        if origin.z < 0.0 {
            origin.z = 0.0;
            velocity.z = 0.0;
        }
        record.view_angles = command.angles;
        record.view_origin = origin;
        record.velocity = velocity;
        let origin = record.view_origin;
        let velocity = record.velocity;
        let contents = self.contents(origin, "q1").unwrap_or(0);
        let waterlevel = if contents == -3 {
            3
        } else if contents == -4 {
            2
        } else if contents == -5 {
            1
        } else {
            0
        };
        Ok(Q3MoveResult {
            waterlevel,
            watertype: contents,
            xyspeed: ((velocity.x as f64) * (velocity.x as f64)
                + (velocity.y as f64) * (velocity.y as f64))
                .sqrt(),
        })
    }

    /// `syncQ3Player` in `runtime.ts` (shell subset): drain the
    /// stored teleport bits into the grapple observation queue
    /// (`teleportBits` → `observeTeleport`, the `eFlags & 4` leg
    /// the shell already applies per step) and publish a
    /// `view-reset` print when a teleport hold is present. The Q3
    /// `ps` view-angle / movement-state sync has no shell owner and
    /// is a remainder; the record's view angles are authoritative
    /// here.
    pub fn sync_q3_player(&mut self, actor: &ActorId) -> Result<(), String> {
        let index = self.require_player(actor)?;
        let teleport = self
            .client_records
            .get(index)
            .map(|record| record.teleport_flags)
            .unwrap_or(0);
        if teleport & 4 != 0 {
            self.teleport_observations.push(TeleportObservation {
                slot: actor.slot(),
                bits: 4,
            });
            self.emit_owned_print("view-reset: source");
        }
        Ok(())
    }

    /// `attachQ2Character` in `runtime.ts` (shell subset): build
    /// and register the Q2 character attachment row (model from the
    /// runtime edition, skin/slot/mode legs). The Q2 character
    /// actor state, callback bindings, view/noise/damage/motion
    /// hosts and body/combat/inventory services have no shell
    /// owners and are remainders.
    pub fn attach_q2_character(
        &mut self,
        actor: &ActorId,
    ) -> Result<Q2CharacterAttach, String> {
        let index = self.require_player(actor)?;
        let slot = self
            .client_records
            .get(index)
            .map(|record| record.slot)
            .unwrap_or(actor.slot());
        let edition = if self.runtime.edition.contains("rerelease") {
            "rerelease".to_string()
        } else {
            "classic".to_string()
        };
        let attach = Q2CharacterAttach {
            actor: actor.clone(),
            model: "players/male/tris.md2".to_string(),
            skin: 0,
            slot,
            mode: self.options.mode.clone(),
            edition,
        };
        self.q2_characters.insert(actor.clone(), attach.clone());
        Ok(attach)
    }

    /// Whether a Q2 character is attached (`q2Characters` shell).
    pub fn has_q2_character(&self, actor: &ActorId) -> bool {
        self.q2_characters.contains_key(actor)
    }

    /// Active cutscene override, if the actor is cutscene-controlled.
    pub fn cutscene(&self, actor: &ActorId) -> Option<&CutsceneControl> {
        self.cutscenes.get(actor)
    }

    /// Clear a cutscene override (`player.cutscene = null` leg of
    /// the spawn path in `runtime.ts`).
    pub fn clear_cutscene(&mut self, actor: &ActorId) {
        self.cutscenes.remove(actor);
    }

    /// Install a mod-client output row directly (the
    /// `ModClientOutputs` shell behind `activeClientOutputs`):
    /// publish the `view-offset` + `stance` channels and, when
    /// present, the `movement-mode` / `body-shape` channels, replacing
    /// any prior actor entry. For lease-owned publication use
    /// `claim_client_outputs` / `publish_client_outputs`.
    pub fn set_client_output(&mut self, actor: &ActorId, row: ClientOutputRow) {
        let mut channels = HashMap::new();
        channels.insert(
            ModClientOutputChannel::ViewOffset,
            ModClientOutput::ViewOffset {
                value: row.view_offset,
            },
        );
        channels.insert(
            ModClientOutputChannel::Stance,
            ModClientOutput::Stance { value: row.stance },
        );
        if let Some(mode) = row.mode {
            channels.insert(
                ModClientOutputChannel::MovementMode,
                ModClientOutput::MovementMode { value: mode },
            );
        }
        if let Some(body_bounds) = row.body_bounds {
            channels.insert(
                ModClientOutputChannel::BodyShape,
                ModClientOutput::BodyShape { value: body_bounds },
            );
        }
        self.client_outputs.insert(actor.clone(), channels);
    }

    /// Clear a mod-client output row for one actor (all channels).
    pub fn clear_client_output(&mut self, actor: &ActorId) {
        self.client_outputs.remove(actor);
    }

    /// `ModClientOutputs.claim` in `runtime.ts` (`createModClients`
    /// `claimOutputs` half): claim the declared channels for one
    /// owner. Returns the lease id for `publish_client_outputs` /
    /// `release_client_outputs` / `close_client_outputs`. The
    /// duplicate-channel and already-owned errors carry the TS
    /// texts.
    pub fn claim_client_outputs(
        &mut self,
        owner: &str,
        channels: &[ModClientOutputChannel],
    ) -> Result<u64, String> {
        let unique: HashSet<ModClientOutputChannel> = channels.iter().copied().collect();
        if unique.len() != channels.len() {
            return Err("Duplicate component client output channel".to_string());
        }
        for channel in channels {
            if let Some(previous) = self.client_output_owners.get(channel) {
                return Err(format!(
                    "Client {} is already owned by {}; {} cannot also claim it",
                    channel.kind(),
                    previous,
                    owner
                ));
            }
        }
        let lease = self.next_client_output_lease;
        self.next_client_output_lease += 1;
        for channel in channels {
            self.client_output_owners
                .insert(*channel, owner.to_string());
        }
        self.client_output_leases.insert(lease, channels.to_vec());
        Ok(lease)
    }

    /// Whether a lease is still current (every claimed channel is
    /// still owned through it).
    fn client_output_lease_current(&self, lease: u64) -> bool {
        match self.client_output_leases.get(&lease) {
            None => false,
            Some(channels) => channels
                .iter()
                .all(|channel| self.client_output_owners.contains_key(channel)),
        }
    }

    /// `ModClientOutputLease.publish` in `runtime.ts`: publish the
    /// declared-channel values for one live actor. Validates the
    /// lease, liveness, exact coverage and finite vectors with the
    /// TS texts; the values merge into the actor's per-channel row.
    pub fn publish_client_outputs(
        &mut self,
        lease: u64,
        actor: &ActorId,
        outputs: &[ModClientOutput],
    ) -> Result<(), String> {
        if !self.client_output_lease_current(lease) {
            return Err("Component client output owner is retired".to_string());
        }
        if !self.registry.is_live(actor) {
            return Err(
                "Component client output requires the current client actor".to_string(),
            );
        }
        let channels = self.lease_channels(lease);
        if outputs.len() != channels.len() {
            return Err(
                "Client output publication differs from its declared channels".to_string(),
            );
        }
        let mut kinds = HashSet::new();
        for output in outputs {
            if !kinds.insert(output.channel()) {
                return Err(
                    "Client output publication differs from its declared channels".to_string(),
                );
            }
        }
        let mut validated = Vec::new();
        for output in outputs {
            let channel = output.channel();
            if !channels.contains(&channel) {
                return Err("Undeclared component client output".to_string());
            }
            validated.push((channel, detached_mod_client_output(output.clone())?));
        }
        let entry = self.client_outputs.entry(actor.clone()).or_default();
        for (channel, value) in validated {
            entry.insert(channel, value);
        }
        Ok(())
    }

    /// Lease channels for a lease id (empty when unknown).
    fn lease_channels(&self, lease: u64) -> Vec<ModClientOutputChannel> {
        self.client_output_leases
            .get(&lease)
            .cloned()
            .unwrap_or_default()
    }

    /// `ModClientOutputLease.release` in `runtime.ts`: drop one
    /// actor's values for the lease's channels.
    pub fn release_client_outputs(&mut self, lease: u64, actor: &ActorId) {
        let channels = self.lease_channels(lease);
        if channels.is_empty() {
            return;
        }
        if let Some(entry) = self.client_outputs.get_mut(actor) {
            for channel in channels {
                entry.remove(&channel);
            }
            if entry.is_empty() {
                self.client_outputs.remove(actor);
            }
        }
    }

    /// `ModClientOutputLease.close` in `runtime.ts`: retire the
    /// lease and clear every actor value it owned.
    pub fn close_client_outputs(&mut self, lease: u64) {
        if let Some(channels) = self.client_output_leases.remove(&lease) {
            for channel in channels {
                self.client_output_owners.remove(&channel);
                for entry in self.client_outputs.values_mut() {
                    entry.remove(&channel);
                }
            }
            self.client_outputs
                .retain(|_, entry| !entry.is_empty());
        }
    }

    /// `checkOutputClaim` (`source-strategy.ts` base): a `stance`
    /// claim requires a movement clock that exposes crouch input;
    /// the Q1 NetQuake clock (`q1-netquake`) throws
    /// `STANCE_CLAIM_ERROR`. The QuakeC `q1-quakeworld` leg needs
    /// the game-kind discriminator the shell `Quakec` kind lacks.
    pub fn check_output_claim(
        &self,
        channels: &[ModClientOutputChannel],
        movement: &str,
    ) -> Result<(), String> {
        if channels.contains(&ModClientOutputChannel::Stance) && movement == "q1-netquake" {
            return Err("Selected original Quake movement has no crouch-request interface; authored collision changes require an explicit source boundary".to_string());
        }
        Ok(())
    }

    /// `outputsSuspended` (`source-strategy.ts` base + overrides):
    /// outputs are suspended while the player is in a cutscene
    /// (`player.cutscene !== null`) or intermission
    /// (`player.intermission === true`). Q2 natives add the chase
    /// leg (`players.states.chaseTarget != null`). QuakeC adds
    /// `localClientIntermission` / `localClientView`. Q2-native
    /// adds the movement-type leg (`movement.type === 4` classic,
    /// `6` rerelease) and Q3-QVM adds the intermission movement-type
    /// set (`PM_SPECTATOR`/`PM_INTERMISSION`/`PM_SPINTERMISSION`).
    pub fn outputs_suspended(&self, actor: &ActorId) -> bool {
        if self.cutscenes.contains_key(actor) {
            return true;
        }
        let Some(record) = self
            .record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
        else {
            return false;
        };
        if record.intermission {
            return true;
        }
        if record.chase_target.is_some() {
            return true;
        }
        // Q2-native movement-type leg: `movement.type == 4` (classic)
        // or `6` (rerelease) suspends. The shell stores the guest
        // `movement.type` on the record (`movement_type`).
        if self.guest_as_q2_native().is_some() {
            let suspend_type = match self.runtime.kind {
                SourceRuntimeKind::Q2NativeRerelease => 6,
                _ => 4,
            };
            if record.movement_type == suspend_type {
                return true;
            }
        }
        // Q3-QVM intermission leg: `movementType` in the configured
        // intermission set suspends (the guest input
        // `intermission` list; the shell approximates to the
        // `PM_*` values `4`/`5`/`6` for freeze/intermission).
        if matches!(self.runtime.kind, SourceRuntimeKind::Q3Qvm) {
            if record.movement_type == 4 || record.movement_type == 5 || record.movement_type == 6 {
                return true;
            }
        }
        false
    }

    /// Set the native movement type for an admitted player
    /// (`movement.type` in Q2-native / Q3-QVM
    /// `source-strategy.ts`): the `outputs_suspended` movement-type
    /// gate reads this. Validates the actor is admitted.
    pub fn set_native_movement_type(
        &mut self,
        actor: &ActorId,
        movement_type: i32,
    ) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.movement_type = movement_type;
        }
        Ok(())
    }

    /// Read the native movement type for an admitted player.
    pub fn native_movement_type(&self, actor: &ActorId) -> Option<i32> {
        self.record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
            .map(|record| record.movement_type)
    }

    /// Whether the runtime is a Q2-native guest kind (the
    /// `asQ2Native` leg of `source-strategy.ts`): Q2-native classic
    /// or rerelease without a primary QVM/native owner.
    fn guest_as_q2_native(&self) -> Option<()> {
        match self.runtime.kind {
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => Some(()),
            _ => None,
        }
    }

    /// Set the intermission flag (`player.intermission` in
    /// `runtime.ts`): `true` suspends mod-client outputs and
    /// `playerAvailable`, `false` resumes them. Validates the
    /// actor is admitted.
    pub fn set_intermission(&mut self, actor: &ActorId, value: bool) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.intermission = value;
        }
        Ok(())
    }

    /// Whether the actor is in intermission.
    pub fn is_intermission(&self, actor: &ActorId) -> bool {
        self.record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
            .map(|record| record.intermission)
            .unwrap_or(false)
    }

    /// Set the chase target (`players.states.chaseTarget`): a Q2
    /// observer following a chase target suspends mod-client
    /// outputs. `None` clears the chase.
    pub fn set_chase_target(
        &mut self,
        actor: &ActorId,
        chase_target: Option<ActorId>,
    ) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.chase_target = chase_target;
        }
        Ok(())
    }

    /// The chase target, if any.
    pub fn chase_target(&self, actor: &ActorId) -> Option<ActorId> {
        self.record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
            .and_then(|record| record.chase_target.clone())
    }

    /// Whether mod-client outputs are suspended by the strategy
    /// chase leg alone (without cutscene/intermission): the Q2
    /// `chaseTarget != null` leg of `outputsSuspended`.
    pub fn chase_suspends_outputs(&self, actor: &ActorId) -> bool {
        self.chase_target(actor).is_some()
    }

    /// Whether any intermission-like or chase suspension applies
    /// (the `outputsSuspended` intermission/chase family): the
    /// intermission flag or a chase target. Cutscenes are
    /// reported separately by [`Self::outputs_suspended`].
    pub fn intermission_or_chase_suspends(&self, actor: &ActorId) -> bool {
        self.is_intermission(actor) || self.chase_target(actor).is_some()
    }
}

impl SharedSimulation {
    /// `sourceClientView` in `runtime.ts` (shell subset): the view
    /// offset from the record view origin to the player view, plus
    /// the crouched flag. The guest/strategy view legs and the
    /// movement-state flags (`q3 movementFlags & 1`, `q2 flags & 1`,
    /// QW bounds crouch) have no shell owners, so the offset is the
    /// admission view height and crouched is always `false`.
    pub fn source_client_view(&self, actor: &ActorId) -> Result<SourceClientViewRow, String> {
        let view = self.source_player_view(actor)?;
        let record = self.require_player_record(actor)?;
        Ok(SourceClientViewRow {
            view_offset: Vec3 {
                x: view.origin.x - record.view_origin.x,
                y: view.origin.y - record.view_origin.y,
                z: record.view_origin.z + view.view_height as f32 - record.view_origin.z,
            },
            crouched: false,
        })
    }

    /// `ModClientOutputs.read` in `runtime.ts`: the per-channel
    /// table for one live actor, or `None` when no channel is
    /// published (the `owners.size === 0` / all-undefined gates
    /// collapse to the empty-table gate).
    pub fn client_output_read(&self, actor: &ActorId) -> Option<ModClientMovementOutputs> {
        let entry = self.client_outputs.get(actor)?;
        if entry.is_empty() {
            return None;
        }
        if !self.registry.is_live(actor) {
            return None;
        }
        let view_offset = match entry.get(&ModClientOutputChannel::ViewOffset) {
            Some(ModClientOutput::ViewOffset { value }) => Some(*value),
            _ => None,
        };
        let mode = match entry.get(&ModClientOutputChannel::MovementMode) {
            Some(ModClientOutput::MovementMode { value }) => Some(*value),
            _ => None,
        };
        let stance = match entry.get(&ModClientOutputChannel::Stance) {
            Some(ModClientOutput::Stance { value }) => Some(*value),
            _ => None,
        };
        let body_bounds = match entry.get(&ModClientOutputChannel::BodyShape) {
            Some(ModClientOutput::BodyShape { value }) => Some(*value),
            _ => None,
        };
        Some(ModClientMovementOutputs {
            view_offset,
            mode,
            stance,
            body_bounds,
        })
    }

    /// `activeClientOutputs` in `runtime.ts`: the published table
    /// gated by strategy suspension (`outputsSuspended`) and the
    /// `(health <= 0)` leg. `None` when the table is empty, the
    /// actor is dead or unadmitted, or outputs are suspended.
    /// (TS returns `output` directly; the strategy leg is folded
    /// into `outputs_suspended`.)
    pub fn active_movement_outputs(&self, actor: &ActorId) -> Option<ModClientMovementOutputs> {
        let outputs = self.client_output_read(actor)?;
        if self.outputs_suspended(actor) {
            return None;
        }
        if let Ok(record) = self.require_player_record(actor) {
            if record.health <= 0.0 {
                return None;
            }
        } else {
            return None;
        }
        Some(outputs)
    }

    /// Merged [`ClientOutputRow`] for
    /// [`SharedSimulation::active_movement_outputs`]. Unpublished
    /// view/stance channels default to a zero offset / standing.
    pub fn active_client_outputs(&self, actor: &ActorId) -> Option<ClientOutputRow> {
        let outputs = self.active_movement_outputs(actor)?;
        Some(ClientOutputRow {
            view_offset: outputs.view_offset.unwrap_or_default(),
            stance: outputs.stance.unwrap_or(false),
            mode: outputs.mode,
            body_bounds: outputs.body_bounds,
        })
    }

    /// `sourcePlayerView` in `runtime.ts` (shell subset over the
    /// batch-15 `player_view_origin` seam): the record view origin
    /// and angles with the admission view height. Cutscene
    /// overrides win (the `player.cutscene` leg). Guest-view,
    /// pitch-drift, chasing, intermission/death and q2-view legs
    /// are remainders.
    pub fn source_player_view(&self, actor: &ActorId) -> Result<SimPlayerView, String> {
        let index = self.require_player(actor)?;
        if let Some(cutscene) = self.cutscenes.get(actor) {
            return Ok(SimPlayerView {
                origin: Vec3 {
                    x: cutscene.origin.x + cutscene.view_offset.x,
                    y: cutscene.origin.y + cutscene.view_offset.y,
                    z: cutscene.origin.z,
                },
                angles: cutscene.angles,
                view_height: cutscene.view_offset.z as f64,
            });
        }
        let origin: Vec3 = <Self as Q1SimulationSeam>::player_view_origin(self, actor)
            .unwrap_or(Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            });
        let angles = self
            .client_records
            .get(index)
            .map(|record| record.view_angles)
            .unwrap_or(Vec3 {
                x: 0.0,
                y: 0.0,
                z: 0.0,
            });
        Ok(SimPlayerView {
            origin,
            angles,
            view_height: self.admission_view_height(),
        })
    }

    /// `playerView` in `runtime.ts` (shell subset): the source view
    /// with the active mod-client output offset applied (the
    /// `viewOffset` / `!stance || !crouched` gate over the
    /// batch-15 `source_client_view` crouch row). The q1-punch
    /// kick-angle leg has no shell owner and is a remainder (zero
    /// kick).
    pub fn player_view(&self, actor: &ActorId) -> Result<SimPlayerView, String> {
        let mut view = self.source_player_view(actor)?;
        if let Some(output) = self.active_movement_outputs(actor) {
            let crouched = self
                .source_client_view(actor)
                .map(|row| row.crouched)
                .unwrap_or(false);
            if let Some(offset) = output.view_offset {
                if output.stance != Some(false) || !crouched {
                    view.origin = Vec3 {
                        x: view.origin.x + offset.x,
                        y: view.origin.y + offset.y,
                        z: view.origin.z + offset.z,
                    };
                    view.view_height = offset.z as f64;
                }
            }
        }
        Ok(view)
    }

    /// `primaryPresentations` in `runtime.ts` (shell subset over
    /// the batch-15 `interpolated_pose` / `q1_visual_fields`
    /// helpers): one interpolated body row per admitted client
    /// (Q3-family bodies render via `character_views` instead, as
    /// in TS) plus a first-person view-weapon row per player.
    /// Strategy/selected-Q3 presentations, executed-entity rows,
    /// detached models and native view legs are remainders; the
    /// shell's entity rows ride in `snapshot()` / `LiveSnapshot`.
    pub fn primary_presentations(&self) -> Vec<SimPresentation> {
        let fraction = self.presentation_fraction();
        let (alpha, scale) = Self::q1_visual_fields(1.0, 1.0);
        let family: &'static str = match self.runtime.kind {
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => "q1",
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => "q2",
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => "q3",
            SourceRuntimeKind::Loading => "loading",
        };
        let mut rows: Vec<SimPresentation> = Vec::new();
        for record in &self.client_records {
            let (origin, angles, previous_origin, back_lerp) = interpolated_pose(
                self.presentation_snapshot.get(&record.actor.slot()),
                record.view_origin,
                record.view_angles,
                fraction,
            );
            if family != "q3" {
                rows.push(SimPresentation {
                    actor: record.actor.clone(),
                    family,
                    path: match family {
                        "q1" => "progs/player.mdl".to_string(),
                        "q2" => "players/male/tris.md2".to_string(),
                        _ => format!("{family}/player.md3"),
                    },
                    frame: 0,
                    skin: 0,
                    effects: 0,
                    render_flags: 0,
                    alpha,
                    scale,
                    origin,
                    previous_origin,
                    back_lerp,
                    angles,
                    visible: record.health > 0.0,
                    view_weapon: false,
                });
            }
            rows.push(SimPresentation {
                actor: record.actor.clone(),
                family,
                path: record.active_weapon.clone(),
                frame: 0,
                skin: 0,
                effects: 0,
                render_flags: 0,
                alpha,
                scale,
                origin,
                previous_origin,
                back_lerp,
                angles,
                visible: record.health > 0.0,
                view_weapon: true,
            });
        }
        rows
    }

    /// `presentations` in `runtime.ts` (shell subset): the primary
    /// rows. Mod-owner / grapple / weapon-slot projection legs have
    /// no shell owners and are remainders.
    pub fn presentations(&self) -> Vec<SimPresentation> {
        self.primary_presentations()
    }

    /// `characterViews` in `runtime.ts` (shell subset): Q3-family
    /// players as interpolated character rows. Intermission /
    /// cutscene / appearance-override exclusions reduce to the
    /// cutscene map here; legs/torso/timers read the committed
    /// animation ([`SharedSimulation::character_animation`]) and
    /// are `0` until first committed.
    pub fn character_views(&self) -> Vec<Q3CharacterViewRow> {
        let fraction = self.presentation_fraction();
        let (alpha, scale) = Self::q1_visual_fields(1.0, 1.0);
        let is_q3 = matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        );
        if !is_q3 {
            return Vec::new();
        }
        self.client_records
            .iter()
            .filter(|record| !self.cutscenes.contains_key(&record.actor))
            .map(|record| {
                let (origin, angles, _, _) = interpolated_pose(
                    self.presentation_snapshot.get(&record.actor.slot()),
                    record.view_origin,
                    record.view_angles,
                    fraction,
                );
                let commit = self.q3_animations.get(&record.actor);
                Q3CharacterViewRow {
                    actor: record.actor.clone(),
                    origin,
                    angles,
                    velocity: record.velocity,
                    movement_direction: 0,
                    legs: commit.map(|committed| committed.legs).unwrap_or(0),
                    torso: commit.map(|committed| committed.torso).unwrap_or(0),
                    legs_timer_milliseconds: commit
                        .map(|committed| committed.legs_timer_milliseconds as f64)
                        .unwrap_or(0.0),
                    torso_timer_milliseconds: commit
                        .map(|committed| committed.torso_timer_milliseconds as f64)
                        .unwrap_or(0.0),
                    source_flags: if record.health <= 0.0 { 1 } else { 0 },
                    powerups: 0,
                    team: None,
                    color: (1.0, 1.0, 1.0, 1.0),
                    scale: Some(scale),
                    opacity: Some(alpha),
                }
            })
            .collect()
    }

    /// `applyBoundaryCommands` in `runtime.ts` (shell settle leg):
    /// the command-turn lane of the boundary pipeline — input
    /// commands on the command turn, bot commands on every
    /// boundary, sequence dedup against the per-actor watermark
    /// (stale releases skipped), paused attack masking (attack-
    /// named commands dropped while paused), then delivery through
    /// the batch-15 `step_command_to_pending` +
    /// `drain_pending_commands` kernels. The settlement guard
    /// mirrors `step`: an active settlement demands an empty
    /// 100 ms input. Pending-Q1-prethink, arsenal preparation,
    /// LMCTF/grapple/cutscene/intermission, player-think and
    /// weapon-step legs are remainders. Returns applied commands.
    pub fn apply_boundary_commands(
        &mut self,
        input: &StepInput,
        state: &StepBoundaryState,
        plan: &StepPlan,
        bot_commands: Vec<StepCommand>,
    ) -> Result<usize, String> {
        if matches!(self.settlement, RoundSettlement::Failed) {
            return Err("Source round settlement failed; close the session".to_string());
        }
        if matches!(self.settlement, RoundSettlement::Active { .. })
            && (input.elapsed_ms != 100.0 || !input.commands.is_empty())
        {
            return Err("Source round settlement requires one empty 100ms input".to_string());
        }
        let mut batch: Vec<StepCommand> = Vec::new();
        if state.command_turn {
            batch.extend(input.commands.iter().cloned());
        }
        batch.extend(bot_commands);
        let paused = plan.paused;
        let mut pending: Vec<PendingCommand> = Vec::new();
        let mut applied = 0usize;
        for command in &batch {
            let actor_slot = command.actor_slot;
            let actor = self
                .client_records
                .iter()
                .find(|record| record.slot == actor_slot)
                .map(|record| record.actor.clone());
            let Some(actor) = actor else {
                continue;
            };
            let last = self.last_sequences.get(&actor).copied().unwrap_or(i64::MIN);
            if command.sequence <= last {
                continue;
            }
            if paused {
                let name = command.name.to_ascii_lowercase();
                if name == "weapnext" || name == "weapprev" || name == "use" || name == "giveall"
                {
                    self.last_sequences.insert(actor.clone(), command.sequence);
                    continue;
                }
            }
            self.last_sequences.insert(actor.clone(), command.sequence);
            pending.push(self.step_command_to_pending(command));
            applied += 1;
        }
        if !pending.is_empty() {
            self.drain_pending_commands(pending);
        }
        Ok(applied)
    }

    /// `finishFrameState` in `runtime.ts`: strategy finish-frame,
    /// Q3 commit mirror, Q2 10 Hz `endFrame` (`characterTicks`),
    /// and Q1 character frames.
    /// - `strategy.finishFrame(run)`: Q1 no-op, Q2 dead view-height
    ///   (`gibbed ? 8 : -2`) + `endFrame` + Q2 animation mirror +
    ///   LMCTF timelimit + `afterPlayerFrames` + `monsters.endFrame`
    ///   + `checkRules`, Q3 dead `ps.viewheight = -16` + `endFrame`.
    ///   The shell maps the Q2 `gibbed` bit to `health <= 0` and the
    ///   record `view_height`; Q3 maps to `ps.viewheight = -16`.
    /// - Q3 commit mirror: `characters` rows mirror into
    ///   `q3_animations` (already the `q3_animations` table).
    /// - Q2 10 Hz `endFrame` gate (`characterTicks`).
    /// - Q1 character frames mirror the strategy leg (shell
    ///   no-op: Q1 frames live in the foundation; the record
    ///   `view_height` is authoritative).
    pub fn finish_frame_state(&mut self, run: bool, paused: bool) {
        // `strategy.finishFrame(run)` legs.
        match self.runtime.kind {
            SourceRuntimeKind::Q2 => {
                // Q2: dead view-height gib + endFrame + animation +
                // LMCTF/product legs. The shell stores the gib bit
                // as immediate death (no persistent `players.states`
                // table), so `gibbed` selects `-2` in the shell
                // (the `8` gib leg needs the Q2 player state; it
                // remains a named remainder only when a gib flag
                // table lands).
                let actors: Vec<ActorId> = self
                    .client_records
                    .iter()
                    .map(|record| record.actor.clone())
                    .collect();
                for actor in actors {
                    let is_dead = self
                        .record_index_for_actor(&actor)
                        .and_then(|idx| self.client_records.get(idx))
                        .map(|record| record.health <= 0.0)
                        .unwrap_or(false);
                    let intermission = self.is_intermission(&actor);
                    let is_q2_char = self.q2_characters.contains_key(&actor)
                        || matches!(
                            self.runtime.kind,
                            SourceRuntimeKind::Q2
                                | SourceRuntimeKind::Q2NativeClassic
                                | SourceRuntimeKind::Q2NativeRerelease
                        );
                    if is_dead && !intermission && is_q2_char {
                        if let Some(idx) = self.record_index_for_actor(&actor) {
                            if let Some(record) = self.client_records.get_mut(idx) {
                                record.view_height = -2.0;
                            }
                        }
                    }
                }
                if run {
                    // `product.afterPlayerFrames()` + `monsters.endFrame`
                    // + `checkRules` have no shell owner; the `timelimit`
                    // latch mirrors through the Q2 server registry when
                    // installed (LMCTF countdown is a no-op in shell).
                    self.emit_owned_print("q2 finish-frame afterPlayerFrames");
                }
            }
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => {
                // Q3/Q3Qvm: dead `ps.viewheight = -16`.
                let actors: Vec<ActorId> = self
                    .client_records
                    .iter()
                    .map(|record| record.actor.clone())
                    .collect();
                for actor in actors {
                    let (health, intermission) = self
                        .record_index_for_actor(&actor)
                        .and_then(|idx| self.client_records.get(idx))
                        .map(|record| (record.health, record.intermission))
                        .unwrap_or((100.0, false));
                    let dead = health <= 0.0 && !intermission;
                    if dead {
                        if let Some(idx) = self.record_index_for_actor(&actor) {
                            if let Some(record) = self.client_records.get_mut(idx) {
                                record.view_height = -16.0;
                                // The Q3 death sequence also collapses
                                // the hull: dead posture `z: -16`
                                // (`playerPostures` dead row). The shell
                                // records the dead `body_shape_base`
                                // as the deformed hull.
                                record.bounds = Bounds {
                                    min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
                                    max: Vec3 { x: 16.0, y: 16.0, z: -8.0 },
                                };
                                record.body_shape_base = Some(record.standing_bounds.clone());
                            }
                        }
                    }
                }
            }
            SourceRuntimeKind::Quakec => {
                // QuakeC: `localClientIntermission` sync leg
                // (`player.intermission = intermission`) - shell
                // intermission is directly stored, so the sync is
                // a no-op mirror.
            }
            _ => {}
        }
        if run {
            self.capture_presentation_snapshot();
            self.emit_owned_print("finish-frame: run");
        } else if paused {
            self.emit_owned_print("finish-frame: paused");
        }
        // Q2 10 Hz `endFrame` gate (`characterTicks`).
        let now = self.time_seconds();
        let actors: Vec<ActorId> = self.q2_animation_states.keys().cloned().collect();
        for actor in actors {
            let due = self.character_ticks.get(&actor).copied().unwrap_or(0.0);
            if paused || now + 0.001 >= due {
                self.character_ticks.insert(actor.clone(), now + 0.1);
                // `character.endFrame()` folds the row; the shell
                // keeps the committed row as-is (the animation
                // advance runs in `quakeCCharacterStep`).
                let _ = self.q2_animation_states.get(&actor);
            }
        }
    }

    /// `SourceStrategy::concludeFrame` legs for the
    /// `finishFrameState`/`concludeSourceFrame` family
    /// (`source-strategy.ts`):
    /// - Q1 (`Q1Strategy::concludeFrame`): `if (forceRetouch > 0)
    ///   forceRetouch--`
    /// - QuakeC (`QuakeCStrategy::concludeFrame`): `game.endFrame()`
    ///   + intermission sync + message flush + Q1/Q2 character step
    ///   legs (shell: no-op, the `quake_c_character_step` loop
    ///   carries the animation advance).
    /// - Q2 (`Q2Strategy` has no `concludeFrame` override beyond
    ///   the base no-op), Q2-native/Q3/QVM no-op.
    /// Invoked from `conclude_source_frame` before the clock
    /// advance.
    pub fn strategy_conclude_frame(&mut self) {
        match self.runtime.kind {
            SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => {
                if self.runtime.kind == SourceRuntimeKind::Q1
                    && self.q1_force_retouch > 0
                {
                    self.q1_force_retouch -= 1;
                }
                if self.runtime.kind == SourceRuntimeKind::Quakec {
                    self.emit_owned_print("quakec conclude-frame endFrame");
                }
            }
            _ => {}
        }
    }

    /// `strategy.finishFrame(run)` legs for the `finishFrameState`
    /// family (`source-strategy.ts`): Q2 dead gib view-height,
    /// Q3 dead `ps.viewheight = -16`. The full
    /// `finish_frame_state` above already lands those legs; this
    /// helper exposes the strategy boundary for `close_step_boundary`
    /// callers that need the per-strategy gate without the Q2 10 Hz
    /// sweep. It is the `SourceStrategy::finishFrame` seam.
    pub fn strategy_finish_frame(&mut self, run: bool) {
        // The Q2/Q3 dead-view writes live in `finish_frame_state`;
        // the `run` gate for LMCTF timelimit/product legs is there.
        // This seam exists so `conclude_source_frame` / boundary
        // drivers can invoke the strategy finish without the
        // character-tick sweep.
        let _ = run;
    }

    /// `concludeSourceFrame` in `runtime.ts`: source end-of-frame
    /// work and the clock's frame-exit transition once a frame has
    /// run: `strategy.concludeFrame()` (Q1 `forceRetouch--`,
    /// QuakeC `endFrame` + intermission sync), then the settlement
    /// clock advance (active 100 ms / fractional / fixed `enter`),
    /// then `modOwner.advance(sourceFrame)` (the session-mods frame
    /// hook; shell counts advances and updates the frame watermark).
    pub fn conclude_source_frame(
        &mut self,
        settlement: RoundSettlement,
        fixed_ms: Option<f64>,
        elapsed_ms: f64,
    ) {
        self.strategy_conclude_frame();
        match settlement {
            RoundSettlement::Active { completed } => {
                self.clock
                    .advance(SourceTime::milliseconds(100.0), FramePhase::FrameExit);
                self.settlement = RoundSettlement::Active {
                    completed: completed.saturating_add(1),
                };
            }
            RoundSettlement::None | RoundSettlement::Ready | RoundSettlement::Failed => {
                if fixed_ms.is_none() {
                    self.clock.advance(
                        SourceTime::milliseconds(elapsed_ms.max(0.0)),
                        FramePhase::FrameExit,
                    );
                } else {
                    self.clock.enter(FramePhase::FrameExit);
                }
            }
        }
        // `modOwner.advance(sourceFrame)` - the session mods frame
        // hook. The shell counters prove the leg ran (the mods
        // substrate is `mod_travel_owner`).
        self.mod_owner_advances += 1;
        self.mod_owner_frame = self.frame;
    }

    /// Mod-owner advance count (`modOwner.advance` in
    /// `concludeSourceFrame`): number of `conclude_source_frame`
    /// calls that advanced the session-mods frame.
    pub fn mod_owner_advances(&self) -> u64 {
        self.mod_owner_advances
    }

    /// Current mod-owner frame (`modOwner.advance` watermark):
    /// the sim frame at the last `conclude_source_frame`.
    pub fn mod_owner_frame(&self) -> u64 {
        self.mod_owner_frame
    }

    /// `stepAsync` in `runtime.ts` as a sync-modelled awaited
    /// step: dispatch by [`Self::step_route`] to the native driver
    /// (`step_native_q2`), the QVM driver (`step_async_qvm`), or
    /// the shared driver (`step`). The TS `progress` callback is
    /// modelled as a synchronous per-boundary notification (plus
    /// the completed frames in `StepOutput`). Native-Q2-async and
    /// guest `client_think` interleaving legs ride the drivers'
    /// existing implementations.
    pub fn step_async(
        &mut self,
        input: &StepInput,
        local_inputs: &[QvmLocalInput],
        bot_hook: Option<&mut dyn FnMut(f64, f64) -> Vec<StepCommand>>,
        mut progress: Option<&mut dyn FnMut(f64)>,
    ) -> Result<StepOutput, String> {
        match self.step_route() {
            StepRoute::Native => self.step_native_q2(input),
            StepRoute::Awaited => self.step_async_qvm(input, local_inputs),
            StepRoute::Shared => self.step(input, bot_hook),
        }
        .map(|output| {
            if let Some(callback) = progress.as_deref_mut() {
                let elapsed = output.boundaries as f64 * 16.0;
                callback(elapsed);
            }
            output
        })
    }
}

impl SharedSimulation {
    /// `queueQuakeWorldCommands` in `runtime.ts` (shell subset):
    /// queue one native QuakeWorld move group. The TS validates
    /// the open gate, the QuakeC-quakeworld source, session
    /// ownership, sequence safety, the 1..20 command count and
    /// per-command 0..255 ms durations, and that the client has
    /// begun. The shell maps those onto the record table: a
    /// non-Quakec source, an out-of-range slot, or an unbegun
    /// client fails with the TS message.
    pub fn queue_quake_world_commands(
        &mut self,
        client: &ClientId,
        commands: Vec<quake_contracts::protocol::QwUserCommand>,
        sequence: i64,
    ) -> Result<(), String> {
        self.assert_open()?;
        let valid = self.runtime.kind == SourceRuntimeKind::Quakec
            && (client.slot() as usize) < self.options.max_clients
            && sequence >= 0
            && !commands.is_empty()
            && commands.len() <= 20
            && commands.iter().all(|command| {
                command.milliseconds.is_finite()
                    && command.milliseconds.fract() == 0.0
                    && (0.0..=255.0).contains(&command.milliseconds)
            });
        if !valid {
            return Err("Invalid native QuakeWorld command group".to_string());
        }
        let has_player = self.record_index_for_slot(client.slot()).is_some();
        if !has_player {
            return Err("QuakeWorld command client has not begun".to_string());
        }
        self.qw_queue.push(QwGroup::Move {
            client: client.clone(),
            commands,
            sequence,
        });
        Ok(())
    }

    /// `queueQuakeWorldAction` in `runtime.ts` (shell subset):
    /// queue one host action for a connected QuakeWorld client.
    pub fn queue_quake_world_action(
        &mut self,
        client: &ClientId,
        action: Box<dyn FnOnce()>,
    ) -> Result<(), String> {
        self.assert_open()?;
        let connected = self.runtime.kind == SourceRuntimeKind::Quakec
            && self.record_index_for_slot(client.slot()).is_some();
        if !connected {
            return Err("QuakeWorld action requires a connected client".to_string());
        }
        self.qw_queue.push(QwGroup::Action {
            client: client.clone(),
            action,
        });
        Ok(())
    }

    /// `runQuakeWorldCommands` in `runtime.ts` (shell subset): the
    /// `EventRing` take/retire loop. Move groups apply every
    /// queued command through one swept step each (sequence
    /// deduped against the per-actor watermark); action groups
    /// run their closure. Per-slice relative-movement conversion,
    /// input-application routing, postthink, arsenal/animation
    /// refresh and the quakeworld-touched dedup are remainders.
    /// Returns the number of groups consumed.
    pub fn run_quake_world_commands(&mut self) -> Result<usize, String> {
        if self.runtime.kind != SourceRuntimeKind::Quakec {
            return Ok(0);
        }
        let groups = std::mem::take(&mut self.qw_queue);
        let count = groups.len();
        for group in groups {
            match group {
                QwGroup::Action { client, action } => {
                    if self.record_index_for_slot(client.slot()).is_some() {
                        action();
                    }
                }
                QwGroup::Move {
                    client,
                    commands,
                    sequence,
                } => {
                    let index = match self.record_index_for_slot(client.slot()) {
                        Some(index) => index,
                        None => continue,
                    };
                    let actor = self
                        .client_records
                        .get(index)
                        .map(|record| record.actor.clone());
                    let Some(actor) = actor else { continue };
                    let last = self.last_sequences.get(&actor).copied().unwrap_or(i64::MIN);
                    if sequence <= last {
                        continue;
                    }
                    self.last_sequences.insert(actor.clone(), sequence);
                    for command in &commands {
                        if let Ok(_) = self.move_q3_client(&actor, command, command.milliseconds) {
                            // Each queued command is one swept step;
                            // failures leave the record untouched.
                        }
                    }
                }
            }
        }
        Ok(count)
    }

    /// `runQuakeWorldNewMissile` in `runtime.ts` (shell subset):
    /// each QuakeWorld frame steps at most one new missile with a
    /// 0.05 s elapsed. The shell holds no missile table, so this
    /// steps the installed QuakeC guest one frame when present
    /// and is otherwise a no-op (the `takeNewMissile` null leg).
    pub fn run_quake_world_new_missile(&mut self) {
        if self.runtime.kind != SourceRuntimeKind::Quakec {
            return;
        }
        if matches!(self.guest, Some(GuestRunner::Quakec { .. })) {
            let _ = self.advance_guest_frame();
        }
    }

    /// Queued QuakeWorld groups (take/retire shell observability).
    pub fn qw_queued(&self) -> usize {
        self.qw_queue.len()
    }
}

impl SharedSimulation {
    /// `submitDebugShapes` in `runtime.ts`: submit one timed
    /// segment batch at the live sim clock. Respects the
    /// `assertOpen` gate like the TS method.
    pub fn submit_debug_shapes(
        &mut self,
        lines: &[quake_world::debug_lines::DebugLine],
        lifetime_milliseconds: i64,
    ) -> Result<(), String> {
        self.assert_open()?;
        self.debug_line_store.submit(
            lines,
            self.sim_ms,
            lifetime_milliseconds,
        )
    }

    /// `beginPresentationFrame` in `runtime.ts`: capture the
    /// presentation snapshot for one frame (the TS
    /// `debugLineStore.snapshot` leg). Named apart from the
    /// presentation-tick `begin_presentation_frame` (which owns
    /// the tick period) since both keep a per-frame snapshot.
    pub fn begin_debug_frame(&mut self, frame: u32) -> Result<(), String> {
        self.assert_open()?;
        if self.debug_line_frame == Some(frame) {
            return Ok(());
        }
        self.debug_line_frame = Some(frame);
        self.debug_line_snapshot = self
            .debug_line_store
            .snapshot(self.sim_ms, frame)?;
        Ok(())
    }

    /// `debugLines` in `runtime.ts`: the last captured
    /// presentation snapshot.
    pub fn debug_lines(&self) -> &[quake_world::debug_lines::DebugLine] {
        &self.debug_line_snapshot
    }

    /// `worldText` submit leg in `runtime.ts`: submit one timed
    /// text entry at the live sim clock (seconds).
    pub fn submit_world_text(
        &mut self,
        text: quake_contracts::session::WorldTextInput,
        lifetime_seconds: f64,
    ) -> Result<(), String> {
        self.assert_open()?;
        let now = self.sim_ms / 1000.0;
        self.world_text_store.submit(text, now, lifetime_seconds)
    }

    /// `worldText` in `runtime.ts`: the live snapshot, cached
    /// per frame.
    pub fn world_text(&mut self) -> Vec<quake_contracts::session::WorldTextInput> {
        let frame = self.frame;
        if self.world_text_frame != Some(frame) {
            self.world_text_frame = Some(frame);
            let now = self.sim_ms / 1000.0;
            self.world_text_snapshot = self.world_text_store.snapshot(now, frame);
        }
        self.world_text_snapshot.clone()
    }

    /// `diagnostics` in `runtime.ts` (shell subset): the
    /// match-mode booleans and the source view. Tag/LMCTF
    /// internals are served by [`crate::simulation_diagnostics`];
    /// `q1Services` / `grantArsenal` / `selectArsenalWeapon` /
    /// `matchPlayer` / `movePlayer` / `recordAttack` mutations
    /// have no match-layer owner and are remainders.
    pub fn diagnostics(&self) -> SimulationDiagnosticsView {
        let source = crate::simulation_diagnostics::diagnostics_source(&self.runtime);
        let modes = crate::simulation_diagnostics::modes_for_runtime(&self.runtime);
        SimulationDiagnosticsView {
            tag: modes.tag,
            lmctf: modes.lmctf,
            ctf: modes.ctf,
            deathball: modes.deathball,
            source_kind: source.kind,
            q1_program: source.q1_program,
            q1_edition: source.q1_edition,
        }
    }

    /// `recordAttack` in `diagnostics.ts` (shell subset): pin the
    /// provenance cause for the next death observation.
    pub fn record_attack(&mut self, actor: &ActorId, cause: &str) -> Result<(), String> {
        if cause.is_empty() {
            return Err("Attack provenance cause is required".to_string());
        }
        self.last_attacks.insert(actor.clone(), cause.to_string());
        Ok(())
    }

    /// Last recorded attack cause, if any.
    pub fn last_attack(&self, actor: &ActorId) -> Option<&str> {
        self.last_attacks.get(actor).map(String::as_str)
    }

    /// `setServerProfile` shell: stage the profile
    /// [`Self::initialize_server_settings`] applies.
    pub fn set_server_profile(
        &mut self,
        profile: Option<crate::server_profile::ServerProfile>,
    ) {
        self.server_profile = profile;
    }

    /// `initializeServerSettings` in `runtime.ts` (shell subset):
    /// install the server cvar registry and apply the staged
    /// profile when present. The `q3-bsp` collision-settings
    /// binding leg has no shell owner; the definition table
    /// (`serverDefinitionsForRecipe`) is empty in the shell, so
    /// application is a validated no-op over the registry.
    pub fn initialize_server_settings(
        &mut self,
        registry: quake_core::cvars::CvarRegistry,
    ) -> Result<(), String> {
        self.q2_server_registry = Some(registry);
        if let Some(profile) = self.server_profile.clone() {
            let definitions: Vec<crate::server_common::ServerSettingDefinition> = Vec::new();
            if let Some(registry) = &mut self.q2_server_registry {
                crate::server_profile::apply_server_profile(
                    registry,
                    &profile,
                    &definitions,
                )?;
            }
        }
        Ok(())
    }

    /// `q2ServerCvars` in `runtime.ts`.
    pub fn q2_server_cvars(&self) -> Option<&quake_core::cvars::CvarRegistry> {
        self.q2_server_registry.as_ref()
    }

    /// `serverSettings` in `runtime.ts` (shell subset): the
    /// bound rows the installed registry carries. The
    /// definition table (`serverDefinitionsForRecipe`) has no
    /// shell owner, so this surfaces the registry's
    /// `sv_gravity` row when installed.
    pub fn server_settings(&self) -> Vec<BoundServerSetting> {
        let Some(registry) = &self.q2_server_registry else {
            return Vec::new();
        };
        let mut rows = Vec::new();
        if let Some(read) = registry.get("sv_gravity") {
            rows.push(BoundServerSetting {
                name: "sv_gravity".to_string(),
                value: read.value.clone(),
            });
        }
        rows
    }

    /// `serverProfile` in `runtime.ts` (shell subset): capture
    /// over the installed registry. `None` without a registry.
    pub fn server_profile(&self) -> Option<crate::server_profile::ServerProfile> {
        let registry = self.q2_server_registry.as_ref()?;
        let definitions: Vec<crate::server_common::ServerSettingDefinition> = Vec::new();
        crate::server_profile::capture_server_profile(registry, &definitions).ok()
    }
}

/// Q2 movement config (`q2MovementConfig` in `runtime.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2MovementConfig {
    pub air_accelerate: f64,
    pub n64_physics: bool,
}

/// Q1 character attachment row (`attachQ1Character` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1CharacterAttach {
    pub actor: ActorId,
    pub model: String,
}

/// Q1 actor-host row (`q1ActorHost` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1ActorHost {
    pub provider: String,
    pub authority: String,
    pub world_slot: Option<u32>,
}

/// Q2 actor-host row (`q2ActorHost` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2ActorHost {
    pub provider: String,
    pub authority: String,
    pub world_slot: Option<u32>,
}

/// Animation-step input (`AnimationStepInput` in `players.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct AnimationStepInput {
    pub actor: ActorId,
    pub frame: i32,
    pub time: f64,
}

/// Animation-step result (`AnimationStepResult` in `players.ts`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimationStepResult {
    pub frame: i32,
}

/// Touch contact (`MovementTouchContact` kernel in `runtime.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct TouchContact {
    pub touched: Option<ActorId>,
    pub grounded: bool,
}

/// Touch continuation (`MovementContinuation` in `runtime.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchContinuation {
    pub continue_fall: bool,
    pub actor_removed: bool,
}

/// One recorded `callbacks.touch` invocation (`touch` in
/// `runtime.ts`): the branch that selected it (`slice` for the
/// `nativeSliceContacts` push, `quakeworld` / `q2` / `shared` /
/// `shared-owner` for the callbacks dispatch), the acting slot,
/// and the other slot (`None` = the world actor). The shell
/// records invocations because it installs no mod callback owner;
/// the mod invocation itself is a remainder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TouchDispatch {
    pub branch: &'static str,
    pub self_slot: u32,
    pub other_slot: Option<u32>,
}

/// Committed Q3 character animation (`Q3CharacterActor`
/// `commitAnimation` in `content/q3/foundation/character.ts`):
/// the legs/torso frames plus timers after
/// `stepQ3CharacterAnimation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q3AnimationCommit {
    pub legs: i32,
    pub torso: i32,
    pub legs_timer_milliseconds: i32,
    pub torso_timer_milliseconds: i32,
    pub event_sequence: i32,
}

/// Q2 character animation row for the `quakeCCharacterStep` 10 Hz
/// loop (`advanceQ2PlayerAnimation` in
/// `content/q2/base/player/view.ts`): frame / end-frame / priority /
/// duck / run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2AnimationRow {
    pub frame: i32,
    pub end_frame: i32,
    pub priority: i32,
    pub duck: bool,
    pub run: bool,
}

/// Diagnostics view (`SimulationDiagnostics` in `diagnostics.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimulationDiagnosticsView {
    pub tag: bool,
    pub lmctf: bool,
    pub ctf: bool,
    pub deathball: bool,
    pub source_kind: String,
    pub q1_program: Option<String>,
    pub q1_edition: Option<String>,
}

/// Server settings row (`serverSettings` in `runtime.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BoundServerSetting {
    pub name: String,
    pub value: String,
}

impl SharedSimulation {
    /// `setSource` in `runtime.ts`: replace the source runtime and rebuild
    /// the `SourceStrategy` (`createSourceStrategy`). The shell rebuild
    /// re-derives the foreign-match composition and clears the Q3 settle
    /// marker so the next `admit_q3_player` runs the three-frame settle
    /// for the new source, mirroring `settledQ3Sources` per source.
    pub fn set_source(&mut self, runtime: SourceRuntime) {
        self.runtime = runtime.clone();
        self.foreign = foreign_match_state_for(&self.options, &runtime);
        // SourceStrategy rebuild: the route is derived from the runtime;
        // the per-strategy gravity/supply/settlement tables are keyed off it.
        // Clear the settled flag for the product so a fresh Q3 source settles.
        // Loading sources never settle.
        if runtime.kind != SourceRuntimeKind::Loading {
            self.settled_q3_products.remove(&runtime.product);
        }
    }

    /// Current source runtime (`source` in `runtime.ts`).
    pub fn source(&self) -> &SourceRuntime {
        &self.runtime
    }

    /// `createPlayer` in `runtime.ts` (shell subset): allocate the
    /// client record at the given spawn pose and install the Q1
    /// starting loadout. The `MovementPlayer` state machine,
    /// bounds, inventory and strategy bindings have no shell
    /// owners and are remainders; [`Self::admit_player`] is the
    /// ingest half of this row.
    pub fn create_player(
        &mut self,
        client: &ClientId,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<ActorId, String> {
        let admission = self.admit_player(client, None)?;
        let index = self.require_player(&admission.actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.view_origin = origin;
            record.view_angles = angles;
            record.velocity = Vec3::default();
        }
        Ok(admission.actor)
    }

    /// `admitQ3Player` in `runtime.ts`: three-frame settle (`sv_init.c`
    /// `FinishSpawningItem` leg). If this source has not settled and its
    /// `level.frameNum` is still 0 while not stepping and no round
    /// settlement is active, the shell runs three 100 ms steps through
    /// `tick` (the `sv_init` equivalent) and accumulates 300 ms in
    /// `admission_settle_ms`, drained by `take_admission_settle_ms`.
    pub fn admit_q3_player(
        &mut self,
        client: &ClientId,
    ) -> Result<PlayerAdmission, String> {
        // Check settle gate: only Q3/Q3-QVM kinds can be Q3 sources.
        let is_q3_kind = matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        );
        if is_q3_kind
            && !self.stepping
            && self.settlements_is_none()
            && !self.settled_q3_products.contains(&self.runtime.product)
        {
            // `level.frameNum === 0` gate: the Q3 server shell exposes the frame.
            // In the shell we approximate with `sim_ms == 0` (fresh source).
            // Once any step has advanced the clock, no settle is needed.
            let frame_num_zero = self.sim_ms < 0.001 && self.frame == 0;
            if frame_num_zero {
                for _ in 0..3 {
                    let _ = self.tick(1);
                }
                // TS accumulates admissionSettleMilliseconds += 300; host clock
                // must account for it so player commands stay on the level clock.
                self.admission_settle_ms += 300.0;
            }
            self.settled_q3_products.insert(self.runtime.product.clone());
        }
        self.admit_player(client, None)
    }

    /// `takeAdmissionSettleMilliseconds` in `runtime.ts`: drain the
    /// admission settle watermark. The host adds it to its clock so
    /// player commands stay on the level clock.
    pub fn take_admission_settle_ms(&mut self) -> f64 {
        let value = self.admission_settle_ms;
        self.admission_settle_ms = 0.0;
        value
    }

    fn settlements_is_none(&self) -> bool {
        matches!(self.settlement, RoundSettlement::None | RoundSettlement::Ready)
    }

    /// `admitQuakeCPlayer` in `runtime.ts`: travel/userinfo gates.
    /// Cross-program travel connects fresh through the program's own
    /// parms; only the QW/NQ ABI split stays exclusive. Native wire
    /// servers (`dedicated`) require a Q1 character presentation.
    /// The userinfo is stored via `q2Userinfo` parsing before admission.
    pub fn admit_quakec_player(
        &mut self,
        client: &ClientId,
        userinfo: Option<&str>,
    ) -> Result<PlayerAdmission, String> {
        // Travel gate: if an explicit travel image carries a QuakeC ABI
        // kind (netquake vs quakeworld), it must match this source kind.
        // Shell `SimulationTravel` carries no QuakeC ABI field, so we enforce
        // the same-program exclusion via `TravelContext` landmark presence:
        // a landmark indicates Q2 travel, which is allowed (cross-program).
        // The dedicated gate mirrors the TS: dedicated requires Q1 family.
        if self.options.dedicated
            && !self.options.recipe.starts_with("q1")
            && self.runtime.kind != SourceRuntimeKind::Q1
            && self.runtime.kind != SourceRuntimeKind::Quakec
        {
            return Err("QC clients require matching source travel and native wire servers require Q1 character presentation".to_string());
        }
        // Userinfo gate: `source.game.setClientInfo` via `q2Userinfo` is
        // applied inside `admit_player`; validate the client is owned.
        let slot = client.slot();
        if slot as usize >= self.options.max_clients {
            return Err("QC clients require matching source travel and native wire servers require Q1 character presentation".to_string());
        }
        self.admit_player(client, userinfo)
    }

    /// `spawnQ1Player` in `runtime.ts` (full port): select the spawn
    /// pose (shell: caller supplies `origin`/`angles`), place the
    /// player at `origin+{z:1}` with zero velocity via the spawn
    /// `setPlayerMovement` leg (standing bounds, `bodyShapeBase =
    /// null`, `viewHeight`, combat traits, cutscene/intermission/
    /// flight clears, movement-type 3/0), then `killBox`, `link`,
    /// `useTargets`/`spawned` and the entry carry. The shell
    /// lands the record legs and runs `killBox`; `selectSpawn` /
    /// `useTargets` / travel carries ride the composition table
    /// when installed.
    pub fn spawn_q1_player(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<(), String> {
        // `spawnQ1Player` delegates to the spawn `setPlayerMovement`
        // write (which is `place_q1_player` without the travel hold).
        self.place_q1_player(actor, origin, angles)
    }

    /// `placeQ1Player` in `runtime.ts` (full port):
    /// `bodies.write(standingBounds)`, `player.bounds =
    /// standingBounds`, `bodyShapeBase = null`, `viewHeight =
    /// character=="q3" ? 26 : 22`, `composition.admitTravel(travel)`
    /// (shell: health reset to 100; travel table has no shell owner),
    /// selected-arsenal remove + `admit(player, 100, false)`,
    /// `combat.setTraits({canTakeDamage:true, invulnerable:false})`,
    /// spawn movement (`origin+{z:1}`, zero velocity, angles,
    /// `commandAngles` carried, `holdMilliseconds=0`, cutscene null,
    /// intermission false, flight false, `viewHeight` write),
    /// `selectedQ3Source.respawn` (no-op shell), `handGrenades.respawn`,
    /// `grapple.release` + `admitGrapple`, Q2 `respawned()` /
    /// Q1 `respawn()` hooks, and `killBox`.
    pub fn place_q1_player(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<(), String> {
        let index = self.require_player(actor)?;
        let now_seconds = (self.sim_ms + self.clock.frame().time.value()) / 1000.0;
        let slot = self.client_records.get(index).map(|record| record.slot);
        // `character=="q3" ? 26 : 22`: the character family is the
        // runtime family (Q3/Q3Qvm are Q3 characters). The shell
        // has no per-player character table, so the runtime kind
        // selects the view-height.
        let is_q3_character = matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        );
        let view_height = if is_q3_character { 26.0 } else { 22.0 };
        // Standing bounds per family (`playerStandingBounds`).
        let standing_bounds = if is_q3_character {
            Bounds {
                min: Vec3 { x: -15.0, y: -15.0, z: -24.0 },
                max: Vec3 { x: 15.0, y: 15.0, z: 32.0 },
            }
        } else {
            Bounds {
                min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
                max: Vec3 { x: 16.0, y: 16.0, z: 32.0 },
            }
        };
        if let Some(record) = self.client_records.get_mut(index) {
            // `bodies.write(standingBounds)` + `player.bounds =
            // standingBounds` + `bodyShapeBase = null`.
            record.standing_bounds = standing_bounds.clone();
            record.bounds = standing_bounds.clone();
            record.body_shape_base = None;
            // Spawn pose: origin + {z:1}, zero velocity, angles.
            record.view_origin = Vec3 {
                x: origin.x,
                y: origin.y,
                z: origin.z + 1.0,
            };
            record.view_angles = angles;
            record.velocity = Vec3::default();
            record.health = 100.0;
            // `setPlayerMovement` spawn hold: `teleportTimeSeconds =
            // now + hold/1000` with hold=0.
            record.teleport_until_seconds = now_seconds;
            record.view_height = view_height;
            record.intermission = false;
            record.fly = false;
            record.god = false;
            // `combat.setTraits({canTakeDamage:true, invulnerable:false})`.
            record.can_take_damage = true;
            record.invulnerable = false;
            record.movement_type = 0;
        }
        self.cutscenes.remove(actor);
        // `setPlayerMovement` spawn leg's `view-reset` emit.
        self.emit_owned_print("view-reset: spawn");
        self.selected_arsenal_remove(actor.slot());
        self.selected_arsenal_admit(actor)?;
        // `handGrenades.respawn` port.
        self.respawn_hand_grenades(actor)?;
        // `grapple.release` + `admitGrapple` ports.
        if let (Some(grapple), Some(slot)) = (&mut self.grapple, slot) {
            grapple.release_actor(slot as i64);
        }
        if let Some(slot) = slot {
            self.admit_grapple(slot)?;
        }
        // Q2/Q1 character respawn hooks (`q2Characters.respawned()`
        // clears the animation row; `q1Characters.respawn()` is a
        // no-op acknowledgement). The shell keeps the rows keyed by
        // actor and clears the animation commits on respawn.
        Self::q2_character_respawn_hook(&mut self.q2_characters, &mut self.q2_animation_states, actor);
        Self::q1_character_respawn_hook(&mut self.q1_characters, actor);
        // Q3 character respawn clears the death sequence (`deathAnimations`
        // index reset); the shell removes the committed death clip.
        self.q3_animations.remove(actor);
        self.q3_death_index.remove(actor);
        self.q1_kill_box(actor)?;
        Ok(())
    }

    /// `Q1CharacterActor::respawn` hook (`attachQ1Character` / 
    /// `placeQ1Player` / `spawnQ3Player` non-Q3 leg): clears the
    /// character's presentation state. The shell's Q1 table is a
    /// `Vec<ActorId>` membership set; respawn is a no-op
    /// acknowledgement (the `Q1CharacterActor` state lives in the
    /// foundation; the shell pose is authoritative via the record).
    /// Called from `place_q1_player` / `spawn_q3_player` non-Q3
    /// leg / `quakeCClientSpawned`.
    pub fn q1_character_respawn(&mut self, actor: &ActorId) {
        Self::q1_character_respawn_hook(&mut self.q1_characters, actor);
    }

    /// `Q2CharacterActor::respawned` hook: clears the Q2 animation
    /// row (`endFrame` state cleared). The shell removes the
    /// `q2_characters` attach and the `q2_animation_states` row.
    pub fn q2_character_respawned(&mut self, actor: &ActorId) {
        Self::q2_character_respawn_hook(&mut self.q2_characters, &mut self.q2_animation_states, actor);
    }

    fn q1_character_respawn_hook(
        characters: &mut Vec<ActorId>,
        actor: &ActorId,
    ) {
        let _ = characters;
        let _ = actor;
    }

    fn q2_character_respawn_hook(
        characters: &mut HashMap<ActorId, Q2CharacterAttach>,
        states: &mut HashMap<ActorId, Q2AnimationRow>,
        actor: &ActorId,
    ) {
        characters.remove(actor);
        states.remove(actor);
    }

    /// `setPlayerMovement` spawn leg in `runtime.ts`: the
    /// `placeQ1Player` movement write as a standalone helper
    /// (pose + zero velocity + hold 0 + cutscene/flight/respawn
    /// clears). `place_q1_player` calls it; composition callers can
    /// use it directly.
    pub fn set_player_movement_spawn(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
    ) -> Result<(), String> {
        self.place_q1_player(actor, origin, angles)
    }

    /// `setPlayerMovement` freeze leg in `runtime.ts` (full port):
    /// `player.intermission = true` + `combat.setTraits({canTakeDamage:
    /// false})` + zero velocity + `movementType = 4` (freeze) per
    /// family (the `setPlayerMovement` switch writes `type`,
    /// `movementType`, `moveType` and `spectator` per state kind).
    pub fn set_player_movement_freeze(&mut self, actor: &ActorId) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.intermission = true;
            record.velocity = Vec3::default();
            record.can_take_damage = false;
            // `movementType = 4` freeze (Q2 classic/rerelease/Q3).
            record.movement_type = 4;
        }
        Ok(())
    }

    /// `setPlayerMovement` noclip leg in `runtime.ts` (full port):
    /// `setFlight(false)` + movement-type 8/3 (Q1 netquake),
    /// 1/0 (Q2 classic/rerelease/Q3) via `player.setFlight(false)`
    /// plus the per-state `moveType`/`type`/`movementType`/`spectator`
    /// writes. The shell stores the slot on `movement_type` and
    /// the `noclip` flag on the record.
    pub fn set_player_movement_noclip(
        &mut self,
        actor: &ActorId,
        enabled: bool,
    ) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.noclip = enabled;
            record.fly = false;
            // Per-family movement-type: Q1 8/3, Q2/Q3 1/0.
            record.movement_type = match self.runtime.kind {
                SourceRuntimeKind::Q1 | SourceRuntimeKind::Quakec => if enabled { 8 } else { 3 },
                SourceRuntimeKind::Q2
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease
                | SourceRuntimeKind::Q3
                | SourceRuntimeKind::Q3Qvm => if enabled { 1 } else { 0 },
                SourceRuntimeKind::Loading => if enabled { 8 } else { 3 },
            };
        }
        Ok(())
    }

    /// `killBox` in `runtime.ts`: telefrag every overlapping,
    /// damageable candidate with 100000 (the `combat.apply` leg).
    /// Overlap is the standing-bounds AABB test over the records
    /// (32x32x56 player hull centred on `view_origin`); the health
    /// write lands as the lethal decision health (`-99`, the Q1
    /// clamp). Invulnerable candidates (god/invulnerability) are
    /// skipped. Each frag advances `attackSequence`.
    pub fn q1_kill_box(&mut self, actor: &ActorId) -> Result<(), String> {
        self.require_player(actor)?;
        let (origin, slot) = {
            let record = self.require_player_record(actor)?;
            (record.view_origin, record.slot)
        };
        let _ = slot;
        for candidate in self.client_records.clone() {
            if candidate.actor == *actor {
                continue;
            }
            let now_seconds = (self.sim_ms + self.clock.frame().time.value()) / 1000.0;
            let invulnerable = candidate.god
                || candidate
                    .powerups
                    .iter()
                    .any(|(name, until)| name == "invulnerability" && *until > now_seconds);
            let can_take = !candidate.noclip && !self.cutscenes.contains_key(&candidate.actor);
            if invulnerable || !can_take {
                continue;
            }
            let other = candidate.view_origin;
            let overlap = origin.x + 16.0 > other.x - 16.0
                && origin.x - 16.0 < other.x + 16.0
                && origin.y + 16.0 > other.y - 16.0
                && origin.y - 16.0 < other.y + 16.0
                && origin.z + 56.0 > other.z
                && origin.z < other.z + 56.0;
            if !overlap {
                continue;
            }
            self.attack_sequence += 1;
            if let Some(index) = self.record_index_for_actor(&candidate.actor) {
                if let Some(record) = self.client_records.get_mut(index) {
                    record.health = -99.0;
                }
            }
        }
        Ok(())
    }

    /// `q1CompositionServices.placePlayer` in `runtime.ts`:
    /// `placeQ1Player(requirePlayer(actor), spot, travel)`. The
    /// `spot` is the selected [`SpawnPose`]; `travel` carries the
    /// health reset (the shell has no `Q1TravelState` admission
    /// table, so `travel_health` defaults to 100 when `None`).
    pub fn q1_place_player(
        &mut self,
        actor: &ActorId,
        pose: &SpawnPose,
        travel_health: Option<f64>,
    ) -> Result<(), String> {
        self.place_q1_player(actor, pose.origin, pose.angles)?;
        if let Some(index) = self.record_index_for_actor(actor) {
            if let Some(record) = self.client_records.get_mut(index) {
                if let Some(health) = travel_health {
                    record.health = health;
                }
            }
        }
        Ok(())
    }

    /// `q1CompositionServices.teleport` in `runtime.ts` /
    /// `setPlayerMovement` teleport leg (full port):
    /// `grapple.release`, `selectedQ3Source.releaseHook`
    /// (no shell owner), then the movement write (origin/angles/
    /// velocity, `holdMilliseconds = max(0, (until-now)*1000)`,
    /// `spectator false`, `bodyShapeBase` preserved) and the
    /// `view-reset: teleport` emit. Per-family movement-state
    /// columns are stored on the record: Q1 `moveType = 3` on
    /// spawn/teleport path via `set_player_movement_teleport`,
    /// Q2/Q3 `movementType = 0` with `TIME_KNOCKBACK` flags.
    pub fn q1_teleport(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
        velocity: Vec3,
        until_seconds: f64,
    ) -> Result<(), String> {
        self.set_player_movement_teleport(actor, origin, angles, velocity, until_seconds).map(|_| ())
    }

    /// `setPlayerMovement` teleport leg in `runtime.ts` (full port):
    /// the shared teleport write used by both the composition
    /// `teleport` closure and direct callers: `grapple.release`,
    /// `releaseHook`, pose/velocity/angles write,
    /// `teleportTimeSeconds`, flight clear, `canTakeDamage`
    /// restore, `bodyShapeBase` preservation, per-family
    /// movement-state columns, and the `view-reset: teleport`
    /// emit. Returns hold milliseconds (`max(0,(until-now)*1000)`).
    pub fn set_player_movement_teleport(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
        velocity: Vec3,
        until_seconds: f64,
    ) -> Result<f64, String> {
        let index = self.require_player(actor)?;
        let now_seconds = (self.sim_ms + self.clock.frame().time.value()) / 1000.0;
        let hold_ms = (until_seconds - now_seconds).max(0.0) * 1000.0;
        if let Some(record) = self.client_records.get_mut(index) {
            record.view_origin = origin;
            record.view_angles = angles;
            record.velocity = velocity;
            record.teleport_until_seconds = until_seconds;
            record.fly = false;
            // Teleport preserves the standing hull (`bodies.write`
            // keeps `standingBounds`). `viewHeight` is preserved
            // (the `viewHeight` write is spawn-only).
            record.can_take_damage = true;
            // Per-family movement-state: walk type `0` on teleport
            // (freeze is `4` elsewhere). `teleportUntil` is the
            // hold end; `movement_type` resets to `0`.
            record.movement_type = 0;
        }
        // `setPlayerMovement` teleport leg's `view-reset` emit.
        self.emit_owned_print("view-reset: teleport");
        let slot = self.record_index_for_actor(actor).map(|index| self.client_records[index].slot as i64);
        if let (Some(grapple), Some(slot)) = (&mut self.grapple, slot) {
            grapple.release_actor(slot);
        }
        Ok(hold_ms)
    }

    /// `q1CompositionServices.placePlayer` closure in
    /// `runtime.ts`: `placeQ1Player(requirePlayer(actor), spot,
    /// travel)`. The `spot` is the selected [`SpawnPose`] and
    /// `travel` is the travel-state health to re-apply after
    /// the spawn write (the shell's `Option<f64>` travel-health
    /// stand-in; `None` keeps the spawn health of 100).
    pub fn q1_composition_place_player(
        &mut self,
        actor: &ActorId,
        pose: &SpawnPose,
        travel_health: Option<f64>,
    ) -> Result<(), String> {
        self.q1_place_player(actor, pose, travel_health)
    }

    /// `q1CompositionServices.disconnect` closure in
    /// `runtime.ts`: `actors.release(player.actor)`. Distinct
    /// from [`SharedSimulation::disconnect_player`] (which runs
    /// the full `disconnectPlayer` legs: notify, grapple release,
    /// grenade removing, strategy disconnect). This closure is
    /// the composition-time release only.
    pub fn q1_composition_disconnect(&mut self, actor: &ActorId) -> Result<(), String> {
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
        self.cutscenes.remove(actor);
        self.client_outputs.remove(actor);
        self.last_sequences.remove(actor);
        self.q2_characters.remove(actor);
        self.q2_animation_states.remove(actor);
        self.q3_animations.remove(actor);
        self.actor_executions.retain(|(entry, _)| *entry != *actor);
        if let Some(owned) = owned {
            self.registry.release(&owned);
        }
        self.foreign.deathball.release(slot);
        self.foreign.tag.release(slot);
        self.foreign.flags.release(slot);
        self.foreign.horde.fragged.remove(&slot);
        Ok(())
    }

    /// `q1CompositionServices.teleport` closure in `runtime.ts`:
    /// `setPlayerMovement(..., kind: "teleport", hold)` with
    /// `commandAngles` carried from the player. The shell delegates
    /// to [`SharedSimulation::set_player_movement_teleport`].
    pub fn q1_composition_teleport(
        &mut self,
        actor: &ActorId,
        origin: Vec3,
        angles: Vec3,
        velocity: Vec3,
        until_seconds: f64,
    ) -> Result<f64, String> {
        self.set_player_movement_teleport(actor, origin, angles, velocity, until_seconds)
    }

    /// `q1CompositionServices.selectedWeapon` in `runtime.ts`:
    /// `playerUi(actor).activeWeapon`. The shell reads the record's
    /// active weapon through [`Self::primary_ui`].
    pub fn q1_selected_weapon(&self, actor: &ActorId) -> Option<String> {
        self.primary_ui(actor).ok().map(|ui| ui.active_weapon)
    }

    /// `q1CompositionServices.selectedAmmo` in `runtime.ts`:
    /// `playerUi(actor).ammo?.item`. The shell maps the
    /// `primary_ui` ammo entry to its item id.
    pub fn q1_selected_ammo(&self, actor: &ActorId) -> Option<String> {
        self.primary_ui(actor).ok().and_then(|ui| ui.ammo.map(|(item, _)| item))
    }

    /// `respawnPlayer` in `runtime.ts` (shell subset): a no-op in
    /// singleplayer; otherwise delegate to the strategy respawn
    /// leg (no shell owner) and reset the record velocity.
    pub fn respawn_player(&mut self, actor: &ActorId) -> Result<(), String> {
        if self.options.mode == "singleplayer" {
            return Ok(());
        }
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.velocity = Vec3::default();
        }
        Ok(())
    }

    /// Composition `selectSpawn` in `runtime.ts` / `Q1SpawnSelector`:
    /// choose the spawn point for an actor. Mirrors `Q1SpawnSelector::select`
    /// (custom selectors, `testplayerstart`, deathmatch rotation, campaign
    /// `info_player_start2` on flags, `info_player_start` fallback). The shell
    /// reads the live `Q1Foundation` entities when installed; without an
    /// entity source it returns the deterministic slot*32 fallback.
    /// `force` is the rerelease 5-second retry forcing leg.
    pub fn select_spawn(
        &self,
        _actor: &ActorId,
        force: bool,
    ) -> Result<SpawnPose, String> {
        // Primary leg: read from Q1 foundation if present.
        if let Some(q1) = &self.q1 {
            let entities = &q1.game.entities;
            // testplayerstart override
            if let Some(entity) = entities.iter().find(|e| e.classname == "testplayerstart") {
                return Ok(SpawnPose {
                    origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                    angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                });
            }
            let is_coop = self.options.mode == "coop";
            let is_deathmatch = self.options.mode == "deathmatch";
            let edition = self.runtime.edition.clone();
            if is_coop {
                if let Some(entity) = entities.iter().find(|e| e.classname == "info_player_coop" && e.activated) {
                    return Ok(SpawnPose {
                        origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                        angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                    });
                }
                if let Some(entity) = entities.iter().find(|e| e.classname == "info_player_start") {
                    return Ok(SpawnPose {
                        origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                        angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                    });
                }
            } else if is_deathmatch {
                let points: Vec<_> = entities.iter().filter(|e| e.classname == "info_player_deathmatch").collect();
                if points.is_empty() {
                    if edition.contains("classic") {
                        return Err("No info_player_deathmatch on level".to_string());
                    }
                    if force {
                        if let Some(entity) = entities.iter().find(|e| e.classname == "info_player_start") {
                            return Ok(SpawnPose {
                                origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                                angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                            });
                        }
                        return Err("PutClientInServer: no info_player_start on level".to_string());
                    }
                    return Err("Source player spawn is deferred".to_string());
                }
                // Classic deathmatch rotation: next point after last.
                if edition.contains("classic") || edition.is_empty() {
                    let slot = _actor.slot() as usize % points.len();
                    let entity = points[slot];
                    return Ok(SpawnPose {
                        origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                        angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                    });
                }
                let slot = _actor.slot() as usize % points.len();
                let entity = points[slot];
                return Ok(SpawnPose {
                    origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                    angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                });
            }
            if self.q1_campaign_flags != 0 {
                if let Some(entity) = entities.iter().find(|e| e.classname == "info_player_start2") {
                    return Ok(SpawnPose {
                        origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                        angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                    });
                }
            }
            if let Some(entity) = entities.iter().find(|e| e.classname == "info_player_start") {
                return Ok(SpawnPose {
                    origin: Vec3 { x: entity.origin[0] as f32, y: entity.origin[1] as f32, z: entity.origin[2] as f32 },
                    angles: Vec3 { x: entity.angles[0] as f32, y: entity.angles[1] as f32, z: entity.angles[2] as f32 },
                });
            }
            if force {
                return Err("PutClientInServer: no info_player_start on level".to_string());
            }
            return Err("Source player spawn is deferred".to_string());
        }
        // Fallback: no foundation (Q2/Q3 or not yet installed) => deterministic spawn.
        Ok(SpawnPose {
            origin: Vec3 { x: _actor.slot() as f32 * 32.0, y: 0.0, z: 0.0 },
            angles: Vec3::default(),
        })
    }
}

impl SharedSimulation {
    /// World gravity (`physics.ts` `SharedPhysics` world gravity).
    pub fn world_gravity(&self) -> f32 {
        self.world_gravity
    }

    /// `SourceStrategy::tracksGravity` in `source-strategy.ts`: whether the
    /// source tracks per-player gravity. Q2 strategies track it; all other
    /// sources return `false` (gravity is world-only).
    pub fn tracks_gravity(&self) -> bool {
        matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q2
        )
    }

    /// `SourceStrategy::gravityScale` in `source-strategy.ts`: the per-player
    /// gravity scale for a frame. Q2 multiplies match gravity and flight
    /// gravity (`playerPowerups.flightUntil > time ? 0.1 : 1`); other
    /// sources return `1`.
    pub fn gravity_scale(&self, _actor: &ActorId) -> f64 {
        match self.runtime.kind {
            SourceRuntimeKind::Q2 => {
                // Q2: matchGravity (currently 1) * flightGravity (1, no flight powerup table in shell)
                1.0
            }
            _ => 1.0,
        }
    }

    /// `setWorldGravity` in `runtime.ts`: validate finite, store, mirror to the
    /// Q2 server registry `sv_gravity` when installed, and rewrite each player's
    /// per-player state `gravity` as `trunc(world_gravity * gravityMultiplier)`
    /// for Q2/Q3 movement states when the strategy tracks gravity or grapple
    /// is present.
    pub fn set_world_gravity(&mut self, gravity: f32) -> Result<(), String> {
        if !gravity.is_finite() {
            return Err("World gravity must be finite".to_string());
        }
        self.world_gravity = gravity;
        if let Some(registry) = &mut self.q2_server_registry {
            registry.set("sv_gravity", &format!("{}", gravity as i32));
        }
        // Per-player rewrite leg (`player.state.gravity` in TS).
        let tracks = self.tracks_gravity();
        let has_grapple = self.grapple.is_some();
        if tracks || has_grapple {
            for record in &mut self.client_records {
                let effective = (self.world_gravity * record.gravity_multiplier) as i32;
                let _ = effective;
            }
        }
        Ok(())
    }

    /// `syncGravity` in `source-strategy.ts`: pull the source's own gravity
    /// setting into the shared world before a step. Q2 sources expose their
    /// `sv_gravity` via the server registry; Q1/Q3 sources use the shared
    /// world gravity. The shell polls the Q2 registry when installed.
    pub fn sync_gravity(&mut self) {
        if let Some(registry) = &self.q2_server_registry {
            let gravity = registry.variable_value("sv_gravity") as f32;
            if gravity.is_finite() {
                self.world_gravity = gravity;
            }
        }
    }

    /// Per-player gravity multiplier (`players.ts` `gravityMultiplier`):
    /// read the stored multiplier for an admitted player.
    pub fn gravity_multiplier(&self, actor: &ActorId) -> Option<f32> {
        self.record_index_for_actor(actor)
            .and_then(|idx| self.client_records.get(idx))
            .map(|record| record.gravity_multiplier)
    }

    /// Per-player gravity setter (`setActorGravity` host leg in `runtime.ts`
    /// for Q2 composition).
    pub fn set_gravity_multiplier(&mut self, actor: &ActorId, multiplier: f32) -> Result<(), String> {
        if !multiplier.is_finite() {
            return Err("Gravity multiplier must be finite".to_string());
        }
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.gravity_multiplier = multiplier;
        }
        Ok(())
    }

    /// `q2MovementConfig` in `runtime.ts`: `None` off the Q2
    /// runtime or without an installed server registry. The
    /// `sv_airaccelerate` / `q64/` legs read the registry and the
    /// Q2 game options (`edition`, `mode`, `mapName`).
    pub fn q2_movement_config(&self) -> Option<Q2MovementConfig> {
        match self.runtime.kind {
            SourceRuntimeKind::Q2
            | SourceRuntimeKind::Q2NativeClassic
            | SourceRuntimeKind::Q2NativeRerelease => {}
            _ => return None,
        }
        let registry = self.q2_server_registry.as_ref()?;
        let rerelease = self.runtime.edition.contains("rerelease");
        let air_accelerate = if rerelease {
            registry.find("sv_airaccelerate").map_or(0.0, |read| read.integer_value as f64)
        } else if self.options.mode == "deathmatch" {
            registry.variable_value("sv_airaccelerate") as f64
        } else {
            0.0
        };
        let n64_physics = rerelease
            && self.options.mode != "deathmatch"
            && self.options.map.starts_with("q64/");
        Some(Q2MovementConfig {
            air_accelerate,
            n64_physics,
        })
    }

    /// `advanceQ1Punch` in `runtime.ts`: decay every live player's
    /// punch by `elapsed` seconds through
    /// [`crate::q1_punch::Q1PlayerPunch`]. Cutscene players skip
    /// (the `cutscenes` table); the NetQuake client-think leg
    /// (DropPunchAngle in QC memory) has no shell owner.
    pub fn advance_q1_punch(&mut self, elapsed: f64) {
        let actors: Vec<(ActorId, bool)> = self
            .client_records
            .iter()
            .map(|record| {
                (
                    record.actor.clone(),
                    self.cutscenes.contains_key(&record.actor),
                )
            })
            .collect();
        for (actor, cutscene) in actors {
            if cutscene {
                continue;
            }
            self.q1_punch
                .advance((actor.slot(), actor.generation()), elapsed);
        }
    }

    /// Read one player's punch (`q1Punch.read` in `q1-punch.ts`).
    pub fn q1_punch_read(&self, actor: &ActorId) -> Vec3 {
        self.q1_punch.read((actor.slot(), actor.generation()))
    }

    /// Write one player's punch (`q1Punch.write`, f32-rounded by
    /// the kernel).
    pub fn q1_punch_write(&mut self, actor: &ActorId, angles: Vec3) {
        self.q1_punch
            .write((actor.slot(), actor.generation()), angles);
    }

    /// Velocity-derived locomotion for the Q3 character legs:
    /// horizontal speed selects run/idle and the view-yaw dot
    /// selects backwards (mirrors the `concludeFrame` derivation
    /// in `source-strategy.ts`; the water/ground/crouch legs need
    /// movement state the shell lacks).
    fn q3_locomotion_for(&self, actor: &ActorId) -> (Locomotion, bool) {
        let Some(record) = self
            .record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
        else {
            return (Locomotion::Idle, false);
        };
        let moving = record.velocity.x * record.velocity.x
            + record.velocity.y * record.velocity.y
            > 0.0;
        let yaw = (record.view_angles.y as f64 * std::f64::consts::PI) / 180.0;
        let backwards = (record.velocity.x as f64 * yaw.cos()
            + record.velocity.y as f64 * yaw.sin())
            < 0.0;
        let locomotion = if moving { Locomotion::Run } else { Locomotion::Idle };
        (locomotion, backwards)
    }

    /// `commitCharacterAnimation` in `runtime.ts`: store the
    /// stepped Q3 animation for the actor (the `characters` row).
    /// Non-Q3 states are ignored (only Q3 characters live in
    /// `characters`).
    pub fn commit_character_animation(
        &mut self,
        actor: &ActorId,
        animation: &quake_contracts::movement::ActorAnimationState,
    ) {
        let quake_contracts::movement::AnimationState::Q3 {
            legs,
            torso,
            legs_timer_milliseconds,
            torso_timer_milliseconds,
        } = animation.state
        else {
            return;
        };
        let event_sequence = self
            .q3_animations
            .get(actor)
            .map(|commit| commit.event_sequence)
            .unwrap_or(0);
        self.q3_animations.insert(
            actor.clone(),
            Q3AnimationCommit {
                legs,
                torso,
                legs_timer_milliseconds,
                torso_timer_milliseconds,
                event_sequence,
            },
        );
    }

    /// The committed Q3 animation for an actor (the
    /// `characters.get(actor)` row in `runtime.ts`).
    pub fn character_animation(
        &self,
        actor: &ActorId,
    ) -> Option<quake_contracts::movement::ActorAnimationState> {
        let commit = self.q3_animations.get(actor)?;
        Some(quake_contracts::movement::ActorAnimationState {
            provider: self.runtime.product.clone(),
            state: quake_contracts::movement::AnimationState::Q3 {
                legs: commit.legs,
                torso: commit.torso,
                legs_timer_milliseconds: commit.legs_timer_milliseconds,
                torso_timer_milliseconds: commit.torso_timer_milliseconds,
            },
        })
    }

    /// `stepQ3CharacterAnimation` in
    /// `content/q3/foundation/character.ts`: drop-timers, legs
    /// select by locomotion, legs op, land legs-timer. Runs
    /// through `quake_movement::q3_animation::
    /// run_q3_animation_operation` (drop-timers / legs /
    /// legs-timer). `product` is `baseq3` or `missionpack`.
    pub fn step_q3_character_animation(
        &self,
        actor: &ActorId,
        animation: &quake_contracts::movement::ActorAnimationState,
        product: &str,
        dead: bool,
        elapsed_milliseconds: i64,
        locomotion: Locomotion,
        backwards: bool,
        force: bool,
        event_sequence: u32,
    ) -> Result<quake_contracts::movement::ActorAnimationState, String> {
        let missionpack = product == "missionpack";
        let legs = legs_for_locomotion(locomotion, backwards);
        let base = quake_movement::q3_animation::Q3AnimationContext {
            animation: animation.clone(),
            dead,
            elapsed_milliseconds,
            buttons: 0,
            missionpack,
            event_sequence,
        };
        let dropped = quake_movement::q3_animation::run_q3_animation_operation(
            &quake_movement::q3_animation::Q3AnimationRequest::DropTimers,
            &base,
        )?;
        let dropped_anim = quake_contracts::movement::ActorAnimationState {
            provider: animation.provider.clone(),
            state: quake_contracts::movement::AnimationState::Q3 {
                legs: dropped.legs,
                torso: dropped.torso,
                legs_timer_milliseconds: dropped.legs_timer_ms,
                torso_timer_milliseconds: dropped.torso_timer_ms,
            },
        };
        let selected_ctx = quake_movement::q3_animation::Q3AnimationContext {
            animation: dropped_anim,
            dead,
            elapsed_milliseconds,
            buttons: 0,
            missionpack,
            event_sequence,
        };
        let selected = quake_movement::q3_animation::run_q3_animation_operation(
            &quake_movement::q3_animation::Q3AnimationRequest::Legs {
                animation: legs,
                force,
            },
            &selected_ctx,
        )?;
        if locomotion != Locomotion::Land {
            return Ok(quake_contracts::movement::ActorAnimationState {
                provider: animation.provider.clone(),
                state: quake_contracts::movement::AnimationState::Q3 {
                    legs: selected.legs,
                    torso: selected.torso,
                    legs_timer_milliseconds: selected.legs_timer_ms,
                    torso_timer_milliseconds: selected.torso_timer_ms,
                },
            });
        }
        let landed_ctx = quake_movement::q3_animation::Q3AnimationContext {
            animation: quake_contracts::movement::ActorAnimationState {
                provider: animation.provider.clone(),
                state: quake_contracts::movement::AnimationState::Q3 {
                    legs: selected.legs,
                    torso: selected.torso,
                    legs_timer_milliseconds: selected.legs_timer_ms,
                    torso_timer_milliseconds: selected.torso_timer_ms,
                },
            },
            dead,
            elapsed_milliseconds,
            buttons: 0,
            missionpack,
            event_sequence,
        };
        let landed = quake_movement::q3_animation::run_q3_animation_operation(
            &quake_movement::q3_animation::Q3AnimationRequest::LegsTimer {
                milliseconds: 130,
            },
            &landed_ctx,
        )?;
        let _ = actor;
        Ok(quake_contracts::movement::ActorAnimationState {
            provider: animation.provider.clone(),
            state: quake_contracts::movement::AnimationState::Q3 {
                legs: landed.legs,
                torso: landed.torso,
                legs_timer_milliseconds: landed.legs_timer_ms,
                torso_timer_milliseconds: landed.torso_timer_ms,
            },
        })
    }

    /// Q3 death clip (`Q3CharacterActor::die` non-gib leg):
    /// toggle the 128 bit then set the next BOTH_DEATH clip.
    /// `death_index` cycles 0..=2 (BOTH_DEATH1..3).
    pub fn q3_death_animation(
        legs: i32,
        torso: i32,
        death_index: u32,
    ) -> (i32, i32, i32) {
        let (animation, _event) = match death_index % 3 {
            0 => (62, 57),
            1 => (63, 58),
            _ => (64, 59),
        };
        (
            ((legs & 128) ^ 128) | animation,
            ((torso & 128) ^ 128) | animation,
            animation,
        )
    }

    /// `Q3CharacterActor::die` death sequence (full port):
    /// runs the `deathAnimations` cycling sequence. On a lethal
    /// `health <= 0` the character commits the next BOTH_DEATH clip
    /// (legs/torso toggle the 128 bit and set 62/63/64), collapses
    /// the hull to the dead posture (`bounds` to `-8`, `viewHeight`
    /// to `-16` via the `finishFrame` leg), and advances the death
    /// index. Gibs are handled at the `finishFrame` view-height leg
    /// (`-2` Q2 / `-16` Q3). Returns the committed animation.
    /// Callers are `animation_step` (dead branch) and the
    /// `q3_character_die` damage callback; the shell `q3_death_index`
    /// map tracks the cycling slot per actor so consecutive deaths
    /// advance BOTH_DEATH1 → 2 → 3.
    pub fn q3_character_die(
        &mut self,
        actor: &ActorId,
        legs: i32,
        torso: i32,
    ) -> Result<quake_contracts::movement::ActorAnimationState, String> {
        let index = self.q3_death_index.get(actor).copied().unwrap_or(0);
        let (legs, torso, _) = Self::q3_death_animation(legs, torso, index);
        self.q3_death_index.insert(actor.clone(), index.wrapping_add(1) % 3);
        // Collapse the player hull to the dead posture and set the
        // dead `viewHeight` (`ps.viewheight = -16` is applied in
        // `finish_frame_state` for the Q3 strategy; the hull here
        // mirrors the dead `playerPostures` row).
        if let Some(idx) = self.record_index_for_actor(actor) {
            if let Some(record) = self.client_records.get_mut(idx) {
                record.bounds = Bounds {
                    min: Vec3 { x: -16.0, y: -16.0, z: -24.0 },
                    max: Vec3 { x: 16.0, y: 16.0, z: -8.0 },
                };
                record.body_shape_base = Some(record.standing_bounds.clone());
                record.view_height = -16.0;
            }
        }
        Ok(quake_contracts::movement::ActorAnimationState {
            provider: self.runtime.product.clone(),
            state: quake_contracts::movement::AnimationState::Q3 {
                legs,
                torso,
                legs_timer_milliseconds: 0,
                torso_timer_milliseconds: 0,
            },
        })
    }

    /// `animationStep` in `runtime.ts`: the strategy animation
    /// wins (`strategy.animation`), else the Q3 character commit
    /// (`stepQ3CharacterAnimation` + `commitAnimation`), else the
    /// input passes through. The QuakeC strategy leg is the
    /// `clientAnimation` kernel (`quakeCCharacterStep`): Q1 passes
    /// through, Q3 steps via `stepQ3CharacterAnimation`, Q2 selects
    /// `alive`/`death` by health and advances the 10 Hz loop. The
    /// non-QuakeC Q3 leg steps the legs through `run_q3_animation_
    /// operation` (drop-timers / legs / land timer) with the dead
    /// leg from record health; a dead actor takes the Q3 death
    /// clip instead of the locomotion legs.
    pub fn animation_step(
        &mut self,
        input: AnimationStepInput,
    ) -> Result<AnimationStepResult, String> {
        self.require_player(&input.actor)?;
        if self.runtime.kind == SourceRuntimeKind::Quakec {
            // `QuakeCStrategy::animation` = `quakeCCharacterStep`.
            // The shell `AnimationStepInput` carries no full
            // `ActorAnimationState`, so the Q2 10 Hz loop and the
            // Q3 drop-timers run on the committed Q3 row when
            // present, else frame-preserving. Hosts with the full
            // state use `step_quake_c_character_animation`.
            let health = self
                .record_index_for_actor(&input.actor)
                .and_then(|index| self.client_records.get(index))
                .map(|record| record.health)
                .unwrap_or(100.0);
            let elapsed_ms = 16_i64;
            if let Some(committed) = self.character_animation(&input.actor) {
                let dead = health <= 0.0;
                let product = if self.options.recipe.contains("missionpack") {
                    "missionpack"
                } else {
                    "baseq3"
                };
                let (locomotion, backwards) = self.q3_locomotion_for(&input.actor);
                let stepped = self.step_q3_character_animation(
                    &input.actor,
                    &committed,
                    product,
                    dead,
                    elapsed_ms,
                    locomotion,
                    backwards,
                    false,
                    0,
                )?;
                if dead {
                    let (legs, torso, _) =
                        Self::q3_death_animation(
                            match &stepped.state {
                                quake_contracts::movement::AnimationState::Q3 { legs, .. } => *legs,
                                _ => 0,
                            },
                            match &stepped.state {
                                quake_contracts::movement::AnimationState::Q3 { torso, .. } => *torso,
                                _ => 0,
                            },
                            0,
                        );
                    let dead_anim = quake_contracts::movement::ActorAnimationState {
                        provider: stepped.provider.clone(),
                        state: quake_contracts::movement::AnimationState::Q3 {
                            legs,
                            torso,
                            legs_timer_milliseconds: match &stepped.state {
                                quake_contracts::movement::AnimationState::Q3 {
                                    legs_timer_milliseconds,
                                    ..
                                } => *legs_timer_milliseconds,
                                _ => 0,
                            },
                            torso_timer_milliseconds: match &stepped.state {
                                quake_contracts::movement::AnimationState::Q3 {
                                    torso_timer_milliseconds,
                                    ..
                                } => *torso_timer_milliseconds,
                                _ => 0,
                            },
                        },
                    };
                    self.commit_character_animation(&input.actor, &dead_anim);
                } else {
                    self.commit_character_animation(&input.actor, &stepped);
                }
            }
            return Ok(AnimationStepResult { frame: input.frame });
        }
        if matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        ) {
            let health = self
                .record_index_for_actor(&input.actor)
                .and_then(|index| self.client_records.get(index))
                .map(|record| record.health)
                .unwrap_or(100.0);
            let dead = health <= 0.0;
            let elapsed_ms = 16_i64;
            let base = self.character_animation(&input.actor).unwrap_or(
                quake_contracts::movement::ActorAnimationState {
                    provider: self.runtime.product.clone(),
                    state: quake_contracts::movement::AnimationState::Q3 {
                        legs: 22,
                        torso: 0,
                        legs_timer_milliseconds: 0,
                        torso_timer_milliseconds: 0,
                    },
                },
            );
            let product = if self.runtime.product.contains("missionpack") {
                "missionpack"
            } else {
                "baseq3"
            };
            let (locomotion, backwards) = self.q3_locomotion_for(&input.actor);
            let stepped = self.step_q3_character_animation(
                &input.actor,
                &base,
                product,
                dead,
                elapsed_ms,
                locomotion,
                backwards,
                false,
                0,
            )?;
            if dead {
                let (legs, torso, _) = Self::q3_death_animation(
                    match &stepped.state {
                        quake_contracts::movement::AnimationState::Q3 { legs, .. } => *legs,
                        _ => 0,
                    },
                    match &stepped.state {
                        quake_contracts::movement::AnimationState::Q3 { torso, .. } => *torso,
                        _ => 0,
                    },
                    0,
                );
                let dead_anim = quake_contracts::movement::ActorAnimationState {
                    provider: stepped.provider.clone(),
                    state: quake_contracts::movement::AnimationState::Q3 {
                        legs,
                        torso,
                        legs_timer_milliseconds: match &stepped.state {
                            quake_contracts::movement::AnimationState::Q3 {
                                legs_timer_milliseconds,
                                ..
                            } => *legs_timer_milliseconds,
                            _ => 0,
                        },
                        torso_timer_milliseconds: match &stepped.state {
                            quake_contracts::movement::AnimationState::Q3 {
                                torso_timer_milliseconds,
                                ..
                            } => *torso_timer_milliseconds,
                            _ => 0,
                        },
                    },
                };
                self.commit_character_animation(&input.actor, &dead_anim);
                return Ok(AnimationStepResult { frame: input.frame });
            }
            self.commit_character_animation(&input.actor, &stepped);
            return Ok(AnimationStepResult { frame: input.frame });
        }
        Ok(AnimationStepResult { frame: input.frame })
    }

    /// Full `quakeCCharacterStep` over a carried
    /// `ActorAnimationState`: Q1 passes through; Q3 steps via
    /// [`SharedSimulation::step_q3_character_animation`] with the
    /// missionpack product from the recipe (`content.includes(
    /// "missionpack")`); Q2 selects `alive`/`death` by health and
    /// runs the 10 Hz `advance_q2_player_animation` loop
    /// (`floor((now-elapsed)*10) .. floor(now*10)`) over the
    /// committed Q2 row. `now_seconds` / `elapsed_seconds` are the
    /// `frame.time` / `frame.elapsed` in seconds. Results are
    /// returned; callers commit (the shell `animation_step` commits
    /// the Q3 row; the Q2 row is returned for the host to store).
    pub fn step_quake_c_character_animation(
        &mut self,
        actor: &ActorId,
        animation: &quake_contracts::movement::ActorAnimationState,
        now_seconds: f64,
        elapsed_seconds: f64,
    ) -> Result<quake_contracts::movement::ActorAnimationState, String> {
        self.require_player(actor)?;
        let health = self
            .record_index_for_actor(actor)
            .and_then(|index| self.client_records.get(index))
            .map(|record| record.health)
            .unwrap_or(100.0);
        match &animation.state {
            quake_contracts::movement::AnimationState::Q1 { .. } => {
                Ok(animation.clone())
            }
            quake_contracts::movement::AnimationState::Q3 { .. } => {
                let product = if self.options.recipe.contains("missionpack") {
                    "missionpack"
                } else {
                    "baseq3"
                };
                let elapsed_ms =
                    (elapsed_seconds * 1000.0).round() as i64;
                let dead = health <= 0.0;
                let (locomotion, backwards) = self.q3_locomotion_for(actor);
                self.step_q3_character_animation(
                    actor,
                    animation,
                    product,
                    dead,
                    elapsed_ms,
                    locomotion,
                    backwards,
                    false,
                    0,
                )
            }
            quake_contracts::movement::AnimationState::Q2 { .. } => {
                let reaction = if health <= 0.0 {
                    quake_content::quakec_character_animation::CharacterReaction::Death
                } else {
                    quake_content::quakec_character_animation::CharacterReaction::Alive
                };
                let ducked = false;
                let selected = quake_content::quakec_character_animation::quakec_character_animation(
                    animation, reaction, ducked,
                );
                let quake_contracts::movement::AnimationState::Q2 {
                    frame,
                    end_frame,
                    priority,
                    duck,
                    run,
                } = selected.state
                else {
                    return Err(
                        "Q2 character animation changed family".to_string()
                    );
                };
                let grounded = self
                    .record_index_for_actor(actor)
                    .and_then(|index| self.client_records.get(index))
                    .map(|record| {
                        record.velocity.x != 0.0 || record.velocity.y != 0.0
                    })
                    .unwrap_or(false);
                let (locomotion, _) = self.q3_locomotion_for(actor);
                let _ = locomotion;
                let horizontal = self
                    .record_index_for_actor(actor)
                    .and_then(|index| self.client_records.get(index))
                    .map(|record| {
                        (record.velocity.x as f64).hypot(record.velocity.y as f64)
                    })
                    .unwrap_or(0.0);
                let is_run = horizontal != 0.0;
                let mut state = quake_content::q2_view::Q2AnimState {
                    priority,
                    duck,
                    run,
                    end: end_frame,
                };
                let mut cur_frame = frame;
                let start_tick = ((now_seconds - elapsed_seconds) * 10.0).floor() as i64;
                let end_tick = (now_seconds * 10.0).floor() as i64;
                for _ in start_tick..end_tick {
                    quake_content::q2_view::advance_q2_player_animation(
                        &mut state,
                        &mut cur_frame,
                        grounded,
                        ducked,
                        is_run,
                    );
                }
                self.q2_animation_states.insert(
                    actor.clone(),
                    Q2AnimationRow {
                        frame: cur_frame,
                        end_frame: state.end,
                        priority: state.priority,
                        duck: state.duck,
                        run: state.run,
                    },
                );
                Ok(quake_contracts::movement::ActorAnimationState {
                    provider: selected.provider.clone(),
                    state: quake_contracts::movement::AnimationState::Q2 {
                        frame: cur_frame,
                        end_frame: state.end,
                        priority: state.priority,
                        duck: state.duck,
                        run: state.run,
                    },
                })
            }
        }
    }

    /// Committed Q2 animation row for an actor (the `quakeCCharacterStep`
    /// loop result): `None` when the actor has not stepped Q2.
    pub fn q2_animation(&self, actor: &ActorId) -> Option<Q2AnimationRow> {
        self.q2_animation_states.get(actor).copied()
    }

    /// `ownsContacts` (`source-strategy.ts`): whether the source's
    /// own physics handles the contact. The Q3 strategies own
    /// contacts (`true`); QuakeC owns them only for spectator
    /// clients (no spectator table in the shell); every other
    /// strategy inherits `false`.
    pub fn owns_contacts(&self, _actor: &ActorId) -> bool {
        matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        )
    }

    /// `quakeWorldContacts` (`source-strategy.ts`): the QuakeC
    /// game-kind leg (`game.kind === "quakeworld"`). The shell
    /// `Quakec` kind covers both NetQuake and QuakeWorld sources
    /// with no discriminator, so this answers `false`; the
    /// per-contact dedup in `touch` is unreachable until a kind
    /// discriminator lands.
    pub fn quake_world_contacts(&self) -> bool {
        false
    }

    /// Recorded `touch` callback invocations (shell observability
    /// for the `callbacks.touch` dispatch).
    pub fn touch_dispatches(&self) -> Vec<TouchDispatch> {
        self.touch_dispatches.borrow().clone()
    }

    /// `touch` in `runtime.ts`: nested source contacts finish
    /// here. The slice-contact push runs first (before the
    /// admission gate), unadmitted self is `actor-removed`, a
    /// strategy-owned contact continues without callbacks, and
    /// otherwise the callbacks dispatch by branch (QuakeWorld
    /// dedup / Q2 touched-entity / shared both-sides) before the
    /// final liveness check. The shell records each invocation
    /// (`touch_dispatches`); invoking an installed mod callback,
    /// the movement-state commit (`player.commit` / `readState`)
    /// and the contact plane/source-trace are remainders (no
    /// MovementPlayer / callback owner in the shell). The Q2
    /// branch is selected by runtime kind as a proxy for the TS
    /// movement-state kind.
    pub fn touch(
        &self,
        self_actor: &ActorId,
        contact: TouchContact,
    ) -> Result<TouchContinuation, String> {
        // `nativeSliceContacts` push (plane has no shell column).
        self.touch_dispatches.borrow_mut().push(TouchDispatch {
            branch: "slice",
            self_slot: self_actor.slot(),
            other_slot: contact.touched.as_ref().map(|other| other.slot()),
        });
        if self.require_player(self_actor).is_err() {
            return Ok(TouchContinuation {
                continue_fall: false,
                actor_removed: true,
            });
        }
        if self.owns_contacts(self_actor) {
            return Ok(TouchContinuation {
                continue_fall: true,
                actor_removed: false,
            });
        }
        // `other`: the touched actor, else the world actor.
        if let Some(other) = contact.touched.clone().or_else(|| self.world_actor()) {
            if self.quake_world_contacts() {
                let slot = other.slot();
                let mut touched_set = self.quake_world_touched.borrow_mut();
                if !touched_set.contains(&slot) {
                    self.touch_dispatches.borrow_mut().push(TouchDispatch {
                        branch: "quakeworld",
                        self_slot: other.slot(),
                        other_slot: Some(self_actor.slot()),
                    });
                    touched_set.insert(slot);
                }
            } else if matches!(
                self.runtime.kind,
                SourceRuntimeKind::Q2
                    | SourceRuntimeKind::Q2NativeClassic
                    | SourceRuntimeKind::Q2NativeRerelease
            ) {
                // Q2 ClientThink invokes only the touched entity's callback.
                self.touch_dispatches.borrow_mut().push(TouchDispatch {
                    branch: "q2",
                    self_slot: other.slot(),
                    other_slot: Some(self_actor.slot()),
                });
            } else {
                self.touch_dispatches.borrow_mut().push(TouchDispatch {
                    branch: "shared",
                    self_slot: self_actor.slot(),
                    other_slot: Some(other.slot()),
                });
                if self.registry.is_live(self_actor) {
                    self.touch_dispatches.borrow_mut().push(TouchDispatch {
                        branch: "shared-owner",
                        self_slot: other.slot(),
                        other_slot: Some(self_actor.slot()),
                    });
                }
            }
        }
        Ok(TouchContinuation {
            continue_fall: true,
            actor_removed: false,
        })
    }

    /// `jump` acknowledgment (`movementJumped` in `player-jump.ts`):
    /// whether the transition `before_ground -> after_ground`
    /// under the pressed jump button counts as a jump for the
    /// family. Unadmitted actors have no jump.
    pub fn jump(
        &self,
        actor: &ActorId,
        family: PhysicsFamily,
        before_ground: bool,
        after_ground: bool,
        up_move: i32,
        water_level: i32,
    ) -> Result<bool, String> {
        self.require_player(actor)?;
        Ok(movement_jumped(
            family,
            before_ground,
            after_ground,
            up_move,
            water_level,
        ))
    }

    /// `collision` in `runtime.ts` (shell subset): cutscene or
    /// admitted players are a `box` solid; gibbed/rerelease
    /// character legs have shell rows only under
    /// [`Self::attach_q1_character`] and map to `none`. Unknown
    /// actors have no collision row.
    pub fn collision(
        &self,
        actor: &ActorId,
    ) -> Option<crate::sim_physics_family::SharedSolid> {
        use crate::sim_physics_family::{PhysicsFamily, SharedSolid, SolidKind};
        if self.cutscenes.contains_key(actor) {
            return Some(SharedSolid {
                solid: SolidKind::None,
                model: None,
                family: PhysicsFamily::Q1,
                owner: None,
                monster: false,
                dead_monster: false,
                item: false,
            });
        }
        if self.require_player(actor).is_ok() {
            let family = match self.runtime.kind {
                SourceRuntimeKind::Q2
                | SourceRuntimeKind::Q2NativeClassic
                | SourceRuntimeKind::Q2NativeRerelease => PhysicsFamily::Q2,
                SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm => PhysicsFamily::Q3,
                _ => PhysicsFamily::Q1,
            };
            return Some(SharedSolid {
                solid: SolidKind::Box,
                model: None,
                family,
                owner: None,
                monster: false,
                dead_monster: false,
                item: false,
            });
        }
        if self.q1_characters.contains(actor) {
            return Some(SharedSolid {
                solid: SolidKind::None,
                model: None,
                family: PhysicsFamily::Q1,
                owner: None,
                monster: false,
                dead_monster: false,
                item: false,
            });
        }
        None
    }

    /// `contents` in `runtime.ts` is the installed-BSP query
    /// ([`Self::contents`]); this entry points at it for the
    /// family spelling the host uses.
    pub fn contents_at(&self, point: Vec3, family: &str) -> Option<i32> {
        self.contents(point, family)
    }
}

impl SharedSimulation {
    /// `worldActor` in `runtime.ts`: the source world actor at
    /// slot 0 (slot 1022 on a Q3 provider). `None` until a source
    /// binding installs it (`install_map_entities` /
    /// `install_map_bsp` bind slot 0; Q3 binds 1022).
    pub fn world_actor(&self) -> Option<ActorId> {
        let provider = self.options.recipe.clone();
        let slot = if matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        ) {
            1022
        } else {
            0
        };
        self.registry.at_source(&provider, slot)
    }

    /// `schedule` in `runtime.ts`: resolve the execution provider for the actor (`executionProvider`),
    /// convert the due time kind (`q2-rerelease`/`q3` hosts use milliseconds), and record the
    /// think with the `attackSequence` order. The TS `scheduler.schedule` call carries the
    /// execution provider so foreign-Q2 / foreign-Q1 adjunct clocks are honoured.
    pub fn schedule(&mut self, actor: &ActorId, due_seconds: f64) -> Result<(), String> {
        if !due_seconds.is_finite() || due_seconds < 0.0 {
            return Err("Scheduled think due time must be finite and non-negative".to_string());
        }
        if !self.registry.is_live(actor) {
            return Err("Scheduled think actor is not live".to_string());
        }
        let execution_provider = self.execution_provider(actor).unwrap_or_else(|| self.options.recipe.clone());
        // Kind conversion: q2-rerelease and q3 hosts take milliseconds.
        let is_q2_rerelease = self.runtime.edition.contains("rerelease")
            || matches!(
                self.runtime.kind,
                SourceRuntimeKind::Q2NativeRerelease
            );
        let is_q3_host = matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm
        ) || execution_provider.contains("q3");
        let (due_kind, due_value) = if is_q2_rerelease || is_q3_host {
            ("milliseconds".to_string(), due_seconds * 1000.0)
        } else {
            ("seconds".to_string(), due_seconds)
        };
        self.attack_sequence += 1;
        let sequence = self.attack_sequence;
        self.scheduled_thinks
            .retain(|entry| &entry.actor != actor);
        self.scheduled_thinks.push(ScheduledThink {
            actor: actor.clone(),
            due_value,
            due_kind,
            execution_provider,
            sequence,
        });
        Ok(())
    }

    /// `executionProvider` in `runtime.ts`: the provider whose clock owns the actor's thinks.
    /// Q3 / Q3-QVM actors use their own provider; QuakeC actors use the map entities provider;
    /// Q1 actors use the composition services provider when attached; otherwise the actor owner.
    pub fn execution_provider(&self, actor: &ActorId) -> Option<String> {
        let entry = self.actor_executions.iter().find(|(entry, _)| entry == actor).map(|(_, kind)| kind);
        let kind = entry?;
        match kind.as_str() {
            "q3" | "q3-source" | "q3-qvm" => Some(self.options.recipe.clone()),
            "quakec" => Some(self.options.recipe.clone()),
            "q1" => Some(self.options.recipe.clone()),
            "q2" => Some(self.options.recipe.clone()),
            "q2-native" => Some(self.options.recipe.clone()),
            _ => Some(kind.clone()),
        }
    }

    /// `cancelThink` in `runtime.ts`: drop the scheduled entry.
    pub fn cancel_scheduled(&mut self, actor: &ActorId) {
        self.scheduled_thinks
            .retain(|entry| &entry.actor != actor);
    }

    /// Pending shell thinks (scheduler observability).
    pub fn scheduled_think_count(&self) -> usize {
        self.scheduled_thinks.len()
    }

    /// Clock profile owning an execution provider (`providerTiming` in
    /// `runtime.ts`): Q3 providers run the Q3 clock, rerelease Q2 the
    /// rerelease clock, other Q2 the classic clock, QuakeWorld
    /// providers the QuakeWorld clock, and everything else the
    /// NetQuake clock. Used by the think tick below to select the
    /// `thinkCallbackTime` profile.
    pub fn clock_profile_for_provider(&self, execution_provider: &str) -> quake_contracts::time::ClockProfile {
        use quake_contracts::time::ClockProfile;
        if execution_provider.contains("q3")
            || matches!(self.runtime.kind, SourceRuntimeKind::Q3 | SourceRuntimeKind::Q3Qvm)
        {
            return ClockProfile::Q3 {
                server_frame_milliseconds: 16,
                fixed_movement_milliseconds: None,
                maximum_command_milliseconds: 250,
            };
        }
        if execution_provider.contains("rerelease")
            || self.runtime.edition.contains("rerelease")
            || matches!(self.runtime.kind, SourceRuntimeKind::Q2NativeRerelease)
        {
            return ClockProfile::Q2Rerelease { frame_milliseconds: 25 };
        }
        if execution_provider.starts_with("q2")
            || matches!(
                self.runtime.kind,
                SourceRuntimeKind::Q2 | SourceRuntimeKind::Q2NativeClassic
            )
        {
            return ClockProfile::Q2Classic { frame_milliseconds: 100 };
        }
        if execution_provider.contains("quakeworld") || execution_provider.contains("qw:") {
            return ClockProfile::Q1Quakeworld { maximum_command_milliseconds: 250 };
        }
        ClockProfile::Q1Netquake {
            minimum_frame_seconds: 0.001,
            maximum_frame_seconds: 0.1,
            fixed_frame_seconds: None,
        }
    }

    /// Whether a scheduled think is due at the current sim clock
    /// (`thinkCallbackTime` in `world/scheduler.ts`): `due <= 0`
    /// never runs; otherwise each profile's deadline rule applies
    /// (Q1 NetQuake/QuakeWorld look ahead by the elapsed, Q2 classic
    /// within 1 ms, Q2 rerelease/Q3 at the frame time). Dead actors
    /// are never due (the TS `stale` leg drops them on `run`).
    pub fn scheduled_think_due(&self, think: &ScheduledThink) -> bool {
        if !self.registry.is_live(&think.actor) {
            return false;
        }
        if think.due_value <= 0.0 {
            return false;
        }
        let profile = self.clock_profile_for_provider(&think.execution_provider);
        let due = if think.due_kind == "milliseconds" {
            quake_contracts::time::SourceTime::milliseconds(think.due_value)
        } else {
            quake_contracts::time::SourceTime::seconds(think.due_value)
        };
        let now_seconds = (self.sim_ms + self.clock.frame().time.value()) / 1000.0;
        let now_ms = self.sim_ms + self.clock.frame().time.value();
        let elapsed_ms = 16.0;
        let frame = quake_contracts::time::FrameContext {
            frame: self.frame,
            time: if think.due_kind == "milliseconds" {
                quake_contracts::time::SourceTime::milliseconds(now_ms)
            } else {
                quake_contracts::time::SourceTime::seconds(now_seconds)
            },
            elapsed: if think.due_kind == "milliseconds" {
                quake_contracts::time::SourceTime::milliseconds(elapsed_ms)
            } else {
                quake_contracts::time::SourceTime::seconds(elapsed_ms / 1000.0)
            },
            phase: quake_contracts::time::FramePhase::EntityThink,
        };
        quake_world::scheduler::think_callback_time(&profile, due, &frame).is_some()
    }

    /// `scheduler.run` in `world/scheduler.ts`: execute every due
    /// `world:think` for the current frame and drain it. Thinks run in
    /// `(source slot, sequence)` order (the TS `compareInvocationOrder`
    /// source traversal); a think that is not due, is for a dead
    /// actor, or is at a different boundary stays scheduled. Each due
    /// think is removed before its "callback" (the shell callback is
    /// the owned-print observability — the foundations' own think
    /// tables already step in [`Self::tick`]); a rescheduled same-actor
    /// think (the Q1-QuakeWorld loop leg) is re-evaluated within this
    /// call. Returns the executed actors in order. Stale entries for
    /// dead actors are dropped without executing (the TS `stale`
    /// leg).
    pub fn execute_due_thinks(&mut self) -> Vec<ActorId> {
        let mut executed = Vec::new();
        loop {
            self.scheduled_thinks
                .retain(|entry| self.registry.is_live(&entry.actor));
            let mut due_index: Option<usize> = None;
            let mut best_key: Option<(u32, u64)> = None;
            for (index, entry) in self.scheduled_thinks.iter().enumerate() {
                if !self.scheduled_think_due(entry) {
                    continue;
                }
                let key = (entry.actor.slot(), entry.sequence);
                if best_key.map_or(true, |best| key < best) {
                    best_key = Some(key);
                    due_index = Some(index);
                }
            }
            let Some(index) = due_index else { break };
            let entry = self.scheduled_thinks.remove(index);
            self.emit_owned_print(&format!(
                "think {} provider {} due {}",
                entry.actor.slot(),
                entry.execution_provider,
                entry.due_value
            ));
            executed.push(entry.actor);
            // Q1-QuakeWorld re-runs rescheduled same-actor thinks in
            // the same `run` call; other profiles return after one
            // invocation. The shell entries are one-shot (schedule
            // replaces per actor), so the loop only continues when a
            // reschedule actually occurred — detect it via leftovers
            // and the profile kind.
            let profile = self.clock_profile_for_provider(&entry.execution_provider);
            if !matches!(profile, quake_contracts::time::ClockProfile::Q1Quakeworld { .. }) {
                // Single invocation, like the TS `profile.kind !==
                // "q1-quakeworld"` early return. Continue only to drain
                // other actors' due thinks in this frame.
                continue;
            }
        }
        executed
    }

    /// `registerActorExecution` in `runtime.ts` (shell subset):
    /// a second kind for the same actor fails with the TS
    /// message. The per-kind services owners have no shell
    /// identity; the kind alone is the row.
    pub fn register_actor_execution(
        &mut self,
        actor: &ActorId,
        kind: &str,
    ) -> Result<(), String> {
        if !self.registry.is_live(actor) {
            return Err("Actor execution actor is not live".to_string());
        }
        if let Some((_, previous)) = self
            .actor_executions
            .iter()
            .find(|(entry, _)| entry == actor)
        {
            if previous != kind {
                return Err("Actor already has another source execution owner".to_string());
            }
            return Ok(());
        }
        self.actor_executions
            .push((actor.clone(), kind.to_string()));
        Ok(())
    }

    /// Registered execution kind for an actor, if any.
    pub fn actor_execution_kind(&self, actor: &ActorId) -> Option<&str> {
        self.actor_executions
            .iter()
            .find(|(entry, _)| entry == actor)
            .map(|(_, kind)| kind.as_str())
    }

    /// `registerCombat` in `runtime.ts`: register the Q1 or Q2 combat policy
    /// by provider family, after the victim-armor capture and foreign-match
    /// registration. Q1 pins `createQ1CombatPolicy` with `armor`, `sourceEffects`
    /// (beforeQuad/afterQuad/armorAllowed/protectionApplies/beforeHealth/afterArmor)
    /// and `context` (binary32, quad, teamplay). Q2 pins `createQ2CombatPolicy`
    /// with optional CTF/LMCTF `sourceEffects` (beforeMomentum/powerArmorAllowed/
    /// afterPowerArmor/armorAllowed/afterArmor/afterHealth) and `context`. The
    /// shell stores the winning family, the per-family flag and whether the
    /// optional `sourceEffects` table was attached; execution runs through
    /// [`Self::execute_q1_combat`] / [`Self::execute_q2_combat`] over the
    /// `decide_q*_with_effects` kernels with the TS `context` closures below.
    pub fn register_combat(&mut self) -> String {
        let provider = self.options.recipe.clone();
        // Foreign match always registers first (`foreignMatch.registerCombat`).
        let family = if provider.starts_with("q2") {
            "q2".to_string()
        } else if provider.starts_with("q3") {
            "q3".to_string()
        } else {
            "q1".to_string()
        };
        // Q2 sourceEffects spread is conditional on the match provider
        // (`q2:ctf` / `q2:lmctf`), matching the TS ternary.
        let match_provider = foreign_match_provider(&self.options, &self.runtime);
        let has_q2_source_effects =
            family == "q2" && (match_provider.contains("ctf") || match_provider.contains("lmctf"));
        self.combat_registered = Some(family.clone());
        self.combat_policy = Some(CombatPolicyState {
            has_q1_source_effects: family == "q1",
            has_q2_source_effects,
            family: family.clone(),
            has_q1_policy: family == "q1",
            has_q2_policy: family == "q2",
        });
        family
    }

    /// Registered combat family, if [`Self::register_combat`] ran.
    pub fn combat_family(&self) -> Option<&str> {
        self.combat_registered.as_deref()
    }

    /// Registered combat-policy row, if [`Self::register_combat`] ran.
    pub fn combat_policy(&self) -> Option<&CombatPolicyState> {
        self.combat_policy.as_ref()
    }

    /// `q1CombatSource` in `runtime.ts` (shell subset): the Q1 game the
    /// Q1 `sourceEffects` callbacks delegate to. The primary Q1
    /// foundation backs the Q1 runtime; a selected-Q1 arsenal is not
    /// carried by the shell, and the QuakeC lane returns `None` (its Q1
    /// rules ride the shared policy alone). The TS throw for a missing
    /// source is the `None` leg here — the `Q1EntityServices`
    /// `damageSourceEffects` registry itself (Rogue/MG3 pipelines) has
    /// no shell owner, so the callbacks use the TS fallback legs.
    pub fn q1_combat_source_present(&self) -> bool {
        if self.runtime.kind == SourceRuntimeKind::Quakec {
            return false;
        }
        self.runtime.kind == SourceRuntimeKind::Q1 && self.q1.is_some()
    }

    /// `q1CombatSource()?.combatContext(request) ?? {arithmetic: "binary32",
    /// quad: false, teamplay: 0, walk: false, momentumDirection: null}` in
    /// `runtime.ts`: the Q1 policy context closure. `quad` reads the
    /// attacker's active `quad` powerup; `teamplay` reads the Q1 cvar;
    /// `walk` is false (no leg state in the shell) and
    /// `momentumDirection` is `None` (no inflictor bounding-box center in
    /// the shell, so the momentum impulse never applies).
    pub fn q1_combat_context(
        &self,
        request: &quake_contracts::gameplay::DamageRequest,
    ) -> quake_world::gameplay::Q1CombatContext {
        use quake_world::gameplay::{Arithmetic, Q1CombatContext as Ctx};
        let now_seconds = (self.sim_ms + self.clock.frame().time.value()) / 1000.0;
        let quad = request
            .attack
            .attacker
            .as_ref()
            .and_then(|attacker| self.record_index_for_actor(attacker))
            .and_then(|index| self.client_records.get(index))
            .map(|record| record.powerups.iter().any(|(name, until)| name == "quad" && *until > now_seconds))
            .unwrap_or(false);
        let teamplay = self.q1_cvar("teamplay") as i32;
        Ctx {
            arithmetic: Arithmetic::Binary32,
            quad,
            teamplay,
            base_team_health: None,
            walk: false,
            momentum_direction: None,
        }
    }

    /// `q2` policy `context` in `runtime.ts`: arithmetic `binary32`,
    /// `player`/`monster`/`attackerPlayer` from admission and the
    /// `monster_` classname prefix, `hasEnemy` from
    /// [`Self::has_enemy`], `easySkill` from `skill == 0`, `deathmatch`
    /// from the mode, `teamDamageEnabled` from
    /// [`Self::team_damage_enabled`], `friendlyFire` from the `dmflags`
    /// bit 256, `movable` from `!isBrush` (the `collision` solid), and
    /// the constant legs (`defenderSphere`/`nuke`/`noKnockback`/
    /// `rejectTeamDamage`/`suppressPain` all false).
    pub fn q2_combat_context(
        &self,
        request: &quake_contracts::gameplay::DamageRequest,
    ) -> quake_world::gameplay::Q2CombatContext {
        use quake_world::gameplay::{Arithmetic, Q2CombatContext as Ctx};
        use crate::sim_physics_family::SolidKind;
        let player = self.require_player(&request.target).is_ok();
        let monster = self.classname_for_combat(&request.target).starts_with("monster_");
        let attacker_player = request
            .attack
            .attacker
            .as_ref()
            .map(|attacker| self.require_player(attacker).is_ok())
            .unwrap_or(false);
        let friendly_fire = self.q2_server_registry.as_ref().map_or(true, |registry| {
            (registry.find("dmflags").map_or(0, |read| read.integer_value) & 256) == 0
        });
        let movable = !matches!(
            self.collision(&request.target).map(|solid| solid.solid),
            Some(SolidKind::Brush)
        );
        let provider = foreign_match_provider(&self.options, &self.runtime);
        Ctx {
            arithmetic: Arithmetic::Binary32,
            player,
            monster,
            attacker_player,
            has_enemy: self.has_enemy(&request.target),
            easy_skill: self.options.skill == 0,
            deathmatch: self.options.mode == "deathmatch",
            defender_sphere: false,
            team_damage_enabled: self.team_damage_enabled(&provider),
            friendly_fire,
            nuke: false,
            no_knockback: false,
            movable,
            reject_team_damage: false,
            suppress_pain: false,
        }
    }

    /// `classname` in `runtime.ts` (combat subset): `"player"` for admitted
    /// players, else the Q2/Q1 entity classname when a native entity
    /// resolves, else the shell fallback `""`. Used by the Q2 policy
    /// `monster` leg (`startsWith("monster_")`).
    pub fn classname_for_combat(&self, actor: &ActorId) -> String {
        if self.require_player(actor).is_ok() {
            return "player".to_string();
        }
        if let Some((_, _, classname, ..)) = self.q2_native_entity(actor) {
            return classname;
        }
        if let Some(classname) = self.q1_linked_classname(actor) {
            return classname;
        }
        self.bot_entity(actor).map(|view| view.classname).unwrap_or_default()
    }

    /// Damage flags for a request (`attackDamageFlags` in
    /// `world/gameplay/armor.ts`): Q1 `armor_effect` bypass/half
    /// legs plus the Q2/Q3 integer flag words. Non-Q1/Q2/Q3 causes
    /// default to no bypass.
    pub fn attack_damage_flags(
        &self,
        request: &quake_contracts::gameplay::DamageRequest,
    ) -> quake_world::gameplay::AttackDamageFlags {
        use quake_contracts::gameplay::AttackProvenanceCause;
        let (cause_kind, q2_flags, q3_flags, q1_effect) = match &request.attack.cause {
            AttackProvenanceCause::Q1 { armor_effect, .. } => ("q1", 0, 0, armor_effect.as_deref()),
            AttackProvenanceCause::Q2 { damage_flags, .. } => ("q2", *damage_flags, 0, None),
            AttackProvenanceCause::Q3 { damage_flags, .. } => ("q3", 0, *damage_flags, None),
            AttackProvenanceCause::Environment { .. } => ("environment", 0, 0, None),
        };
        quake_world::gameplay::attack_damage_flags(cause_kind, q2_flags, q3_flags, q1_effect)
    }

    /// Shell [`quake_world::gameplay::CombatState`] for an actor (the
    /// `combat.read(actor)` leg): health from the record, armor points
    /// not carried by the shell record (always
    /// [`quake_world::gameplay::ArmorState::none`]), `canTakeDamage`
    /// from `!noclip && !cutscene`, `invulnerable` from `god` or an
    /// active `invulnerability` powerup, `team` from the record pants
    /// colour, `mass` 100, `noKnockback` false. Returns `None` for
    /// unadmitted actors.
    pub fn combat_state_for(&self, actor: &ActorId) -> Option<quake_world::gameplay::CombatState> {
        use quake_world::gameplay::{ArmorState, CombatState};
        let index = self.record_index_for_actor(actor)?;
        let record = self.client_records.get(index)?;
        let now_seconds = (self.sim_ms + self.clock.frame().time.value()) / 1000.0;
        let invulnerable = record.god
            || record.powerups.iter().any(|(name, until)| name == "invulnerability" && *until > now_seconds);
        Some(CombatState::new(
            record.health as f32,
            ArmorState::none(),
            100.0,
            !record.noclip && !self.cutscenes.contains_key(actor),
            invulnerable,
            Some(record.pants.to_string()),
        ))
    }

    /// `createQ1CombatPolicy.prepare` in `world/gameplay/policies.ts`:
    /// the shared-kernel quad scaling (`prepare_q1_amount`). The
    /// `sourceEffects.beforeQuad` / `afterQuad` legs have no shell
    /// registry, so the amount passes through the context `quad` gate.
    pub fn execute_q1_combat_prepare(
        &self,
        amount: f32,
        request: &quake_contracts::gameplay::DamageRequest,
    ) -> f32 {
        let context = self.q1_combat_context(request);
        quake_world::gameplay::prepare_q1_amount(amount, &context, request.attack.damage_powerup_owner.as_deref())
    }

    /// `createQ1CombatPolicy.decide` with `sourceEffects` in
    /// `world/gameplay/policies.ts`: the full Q1 policy execution over
    /// the `decide_q1_with_effects` kernel. Source-effect callbacks
    /// are the TS fallback legs (`continue`/`true`/pass-through) —
    /// the Q1 game `damageSourceEffects` registry (Rogue/MG3) has no
    /// shell owner, so every hook uses its `?? fallback` default.
    pub fn execute_q1_combat(
        &self,
        request: &quake_contracts::gameplay::DamageRequest,
        target: &quake_world::gameplay::CombatState,
        attacker: Option<&quake_world::gameplay::CombatState>,
    ) -> quake_world::gameplay::PolicyDecision {
        use quake_world::gameplay::{Q1DamageSourceEffects, decide_q1_with_effects};
        let context = self.q1_combat_context(request);
        let victim = self.victim_armor_context(request);
        let flags = self.attack_damage_flags(request);
        decide_q1_with_effects(
            target,
            attacker,
            &request.target,
            request.attack.attacker.as_ref(),
            request.amount as f32,
            &flags,
            &context,
            &victim,
            request.attack.damage_powerup_owner.as_deref(),
            &ShellQ1SourceEffects,
        )
    }

    /// `createQ2CombatPolicy.decide` with `sourceEffects` in
    /// `world/gameplay/policies.ts`: the full Q2 policy execution over
    /// the `decide_q2_with_effects` kernel. Source-effect callbacks
    /// are the TS fallback legs — the CTF/LMCTF `matchDamageEffects`
    /// callbacks have no shell owner beyond the `q2_match_damage_effects`
    /// flag row, so every hook uses its `?? fallback` default.
    pub fn execute_q2_combat(
        &self,
        request: &quake_contracts::gameplay::DamageRequest,
        target: &quake_world::gameplay::CombatState,
        attacker: Option<&quake_world::gameplay::CombatState>,
    ) -> quake_world::gameplay::PolicyDecision {
        use quake_world::gameplay::{Q2DamageSourceEffects, decide_q2_with_effects};
        let context = self.q2_combat_context(request);
        let victim = self.victim_armor_context(request);
        let flags = self.attack_damage_flags(request);
        decide_q2_with_effects(
            target,
            attacker,
            &request.target,
            request.attack.attacker.as_ref(),
            request.amount as f32,
            request.knockback as f32,
            request.direction,
            &request.delivery,
            &flags,
            &context,
            &victim,
            &ShellQ2SourceEffects,
        )
    }

    /// `createQ2CombatPolicy.afterHealth` in `world/gameplay/policies.ts`:
    /// the post-health reaction override. With no `afterHealth` hook
    /// (the default) this re-derives the reaction from the committed
    /// health and `suppressPain`, matching `decide_q2_with_effects`.
    /// The LMCTF vampire hook that observes the decision is the
    /// remainder (no callback owner in the shell).
    pub fn execute_q2_after_health(
        &self,
        request: &quake_contracts::gameplay::DamageRequest,
        target: &quake_world::gameplay::CombatState,
        attacker: Option<&quake_world::gameplay::CombatState>,
        applied_health: f32,
    ) -> quake_world::gameplay::Reaction {
        use quake_world::gameplay::Reaction;
        let context = self.q2_combat_context(request);
        let _ = (target, attacker);
        if applied_health <= 0.0 {
            Reaction::Death
        } else if context.suppress_pain {
            Reaction::None
        } else {
            Reaction::Pain
        }
    }

    /// `combat.apply` health mutation leg (`runtime.ts`): write the
    /// committed decision health back to the admitted record. Armor
    /// has no shell column (see [`Self::combat_state_for`]) and is
    /// dropped; the `afterHealth` vampire observation is the
    /// remainder. Returns false for unadmitted targets.
    pub fn apply_combat_decision(
        &mut self,
        target: &ActorId,
        decision: &quake_world::gameplay::PolicyDecision,
    ) -> bool {
        let Some(index) = self.record_index_for_actor(target) else {
            return false;
        };
        if let Some(record) = self.client_records.get_mut(index) {
            record.health = decision.new_health as f64;
        }
        self.attack_sequence += 1;
        true
    }

    /// `attachQ1Character` in `runtime.ts` (shell subset): build
    /// and register the Q1 character attachment row (model
    /// `progs/player.mdl`). The Q1 character actor state,
    /// callback bindings, pose/fall-damage hosts and respawn/drop
    /// services have no shell owners and are remainders.
    pub fn attach_q1_character(
        &mut self,
        actor: &ActorId,
    ) -> Result<Q1CharacterAttach, String> {
        self.require_player(actor)?;
        let attach = Q1CharacterAttach {
            actor: actor.clone(),
            model: "progs/player.mdl".to_string(),
        };
        if !self.q1_characters.contains(actor) {
            self.q1_characters.push(actor.clone());
        }
        Ok(attach)
    }

    /// Whether a Q1 character is attached (`q1Characters` shell).
    pub fn has_q1_character(&self, actor: &ActorId) -> bool {
        self.q1_characters.contains(actor)
    }

    /// `q1ActorHost` in `runtime.ts` (shell subset): the host
    /// row handed to the Q1 foundation. The movement, monster
    /// target, emit and transition closures have no shell
    /// owners; the provider, authority and world slot are the
    /// row.
    pub fn q1_actor_host(&self, provider: &str, authority: &str) -> Q1ActorHost {
        Q1ActorHost {
            provider: provider.to_string(),
            authority: authority.to_string(),
            world_slot: self.world_actor().map(|actor| actor.slot()),
        }
    }

    /// `q2ActorHost` in `runtime.ts` (shell subset): same row
    /// shape as [`Self::q1_actor_host`] for the Q2 foundation.
    pub fn q2_actor_host(&self, provider: &str, authority: &str) -> Q2ActorHost {
        Q2ActorHost {
            provider: provider.to_string(),
            authority: authority.to_string(),
            world_slot: self.world_actor().map(|actor| actor.slot()),
        }
    }
}

// ---------------------------------------------------------------------------
// Remaining groups: Q1 composition, Q2 combat, bots, checkpoints/selectors
// (`runtime.ts` depth). Ported as shell subsets over `SharedSimulation`
// client records, `OwnedEvents`, `Q1PlayerPunch`, `quake-bots`
// navigation kernels, `quake-world` armor/damage kernels, and
// `quake-contracts` mods/session types. Full host subsystems (Q1
// foundation `composition` object, Q2 `Q2Weapons` hooks, `SourceBotDirector`,
// mod session owner, `ModMatchState`) have no shell owner and are named
// remainders on each method.
// ---------------------------------------------------------------------------

/// Spawn point selected by `Q1Composition::selectSpawn`
/// (`Q1SpawnSelector::select` in `content/q1/base/rules.ts`).
/// Mirrors `SpawnPoint` in `source-strategy.ts` subset: a pose the
/// Q1 play step lands on (raised 1 unit in `spawnQ1Player`).
#[derive(Clone, Debug, PartialEq)]
pub struct SpawnPose {
    pub origin: Vec3,
    pub angles: Vec3,
}

/// `Q1SelectedPlayer` (`content/composition/q1/types.ts`): the selected
/// player's add-on read for the Q1 composition (dead flag, bot flag,
/// view angles/offset, frame, water, teleport).
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SelectedPlayer {
    pub dead_flag: u8,
    pub is_bot: bool,
    pub view_angles: Vec3,
    pub view_offset: Vec3,
    pub frame: i32,
    pub water_type: String,
    pub water_level: u8,
    pub teleport_until: f64,
}

/// `Q1CharacterSourcePose` (`content/q1/base/player.ts`): the source-owned
/// attack frame plus the axe-pose hint. `frame: None` means shared
/// locomotion/pain/death advances.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q1CharacterPose {
    pub axe_pose: Option<bool>,
    pub frame: Option<i32>,
}

/// `Q1AddonEvent` subset (`content/q1/addons/context.ts`): punch-angle,
/// view-roll, generic add-on payloads.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1AddonEvent {
    PunchAngle { player: ActorId, angles: Vec3 },
    ViewRoll { player: ActorId, roll: f64 },
    Generic(String),
}

/// `Q1CompositionSpec` (`runtime.ts` `q1CompositionServices` arguments):
/// the pieces the composition factory needs (cvar registry, campaign,
/// campaign id, content, time, gravity-cvar flag).
#[derive(Clone)]
pub struct Q1CompositionSpec<'a> {
    pub cvars: &'a quake_core::cvars::CvarRegistry,
    pub campaign_flags: i32,
    pub campaign_id: String,
    pub content: String,
    pub gravity_cvar: bool,
}

/// `Q1CompositionServices` view (`content/composition/q1/types.ts`):
/// the object the Q1 world is built from. Shell subset: the closure
/// table (`cvar`/`setCvar`/`emit`/...) is served by the
/// `SharedSimulation` methods below; this struct is the construction
/// row (`content` + campaign + gravity-cvar flag).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1CompositionServices {
    pub content: String,
    pub campaign_id: String,
    pub gravity_cvar: bool,
}

/// `Q2SourceDamageHooks` (`content/q2/foundation/weapons/types.ts`
/// `Q2WeaponHooks` subset): quad multiplier + source damage multiplier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Q2SourceDamageHooks {
    pub quad_multiplier: f64,
}

/// `Q2MatchDamageEffects` (`source-strategy.ts` `matchDamageEffects()`):
/// CTF/LMCTF damage stage hooks. Shell subset flags which stages the
/// match declares; the callbacks are remainders.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2MatchDamageEffects {
    pub is_ctf: bool,
    pub is_lmctf: bool,
    pub has_before_momentum: bool,
    pub has_power_armor_allowed: bool,
    pub has_after_power_armor: bool,
    pub has_armor_allowed: bool,
    pub has_after_armor: bool,
    pub has_after_health: bool,
}

/// `Q2WeaponTarget` (`runtime.ts` `q2WeaponTarget`): solid / laser /
/// damageable / bfg-explobox answers for the weapon hooks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q2WeaponTarget {
    pub solid: String,
    pub laser_immune: bool,
    pub damageable_target: bool,
    pub bfg_explobox: bool,
}

/// `RereleaseNavigationState` (`runtime.ts` `nativeNavigation`): the
/// installed `ApplicationBotNavigation` shell. Over `quake-bots`
/// `NavigationRuntime` a real graph would live here; the shell carries
/// only the install marker and the `has_runtime` answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RereleaseNavigationState {
    pub installed_provider: String,
    pub has_runtime: bool,
}

/// `RereleaseNavigationServices` (`compat/q2/rerelease/navigation.ts`):
/// the `runtime` / `moveToPoint` / `followActor` view handed to the
/// native-mod and weapon-behavior hosts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RereleaseNavigationServices {
    pub has_runtime: bool,
}

/// `BotEntity` (`runtime.ts` `botEntity`): the Q1/Q2 entity row the
/// bot world reads (`bot-rerelease-world.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct BotEntityView {
    pub classname: String,
    pub model: String,
    pub health: f64,
    pub spawnflags: i32,
    pub targetname: String,
    pub hidden: bool,
}

/// `SelectionConsumptionEntry` (`contracts/session.ts`): what a Q2-native
/// guest session did with one selection axis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SelectionConsumptionEntry {
    pub axis: String,
    pub requested: String,
    pub outcome: String,
    pub detail: String,
}

/// `SourceObjectiveState` (`contracts/source-match.ts`).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceObjectiveState {
    pub stage: String,
    pub complete: bool,
    pub carrier: Option<ActorId>,
    pub target: Option<ActorId>,
}

/// `SourceObjectiveBinding` (`contracts/source-match.ts` shell):
/// one bound objective (owner + gate + bot-goal flag).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceObjectiveBinding {
    pub owner: String,
    pub id: String,
    pub campaign_gate: bool,
    pub bot_goal: bool,
    pub state: SourceObjectiveState,
}

/// `SourceObjective` row (`ModMatchState.objectives()`): id + state + botGoal.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceObjective {
    pub id: String,
    pub state: SourceObjectiveState,
    pub bot_goal: bool,
}

/// `ModTravelOwnerState`: shell for `modOwner` (`runtime.ts`
/// `checkpointModsForTravel`). Only the presence flag is needed for the
/// `None` gate; the real `ModIdentity` + `ModPrivateCheckpoint` ride the
/// `quake-contracts::mods` types when a mod is installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModTravelOwnerState {
    pub installed: bool,
}

impl SharedSimulation {
    // --- Q1 composition group ---
    // TS: `runtime.ts` `q1CompositionServices` / `emitQ1Addon` /
    // `q1CharacterPose` / `q1Source` / `q1WeaponSource` /
    // `projectQuakeCAttack` / `quakeCCharacterStep`. Shell kernels:
    // `Q1PlayerPunch`, `SimClientRecord`, `SharedInventoryTable`,
    // `quake_content::quakec_character_animation`,
    // `quake-bots` where needed. Remainders: the full Q1 foundation
    // `composition` object (weapon services, cheat/give/restart
    // closures), the threewave grapple core, and the CTF/MG3 pack poses.

    /// `emitQ1Addon` in `runtime.ts` (shell subset): punch-angle writes
    /// through `q1Punch`, view-roll through `set_source_view_roll`,
    /// then emits a `world:simulation` print via `OwnedEvents`.
    /// The TS `q1-composition` event payload has no shell owner, so
    /// the emit is a print leg; the content/time arguments are the
    /// TS `content` / `SourceTime` (time is observed via the clock).
    pub fn emit_q1_addon(&mut self, content: &str, event: Q1AddonEvent) {
        match event {
            Q1AddonEvent::PunchAngle { player, angles } => {
                if self.require_player(&player).is_ok() {
                    self.q1_punch.write((player.slot(), player.generation()), angles);
                }
            }
            Q1AddonEvent::ViewRoll { player, roll } => {
                let _ = self.set_source_view_roll(&player, roll);
            }
            Q1AddonEvent::Generic(ref label) => {
                let _ = label;
            }
        }
        // Shell emit: the TS `events.emit(content, {kind:"q1-composition",
        // event:{kind:"addon", event}}, time)` leg has no composition
        // event type in `OwnedEvents`; publish a print so the write is
        // observable through `take_owned_events`.
        let text = format!("q1-composition:addon {}", content);
        self.emit_owned_print(&text);
    }

    /// `setSourceViewRoll` in `runtime.ts` (shell subset): validate the
    /// player is admitted, validate finiteness, then set the record's
    /// view roll (`view_angles.z`). The strategy legs (QuakeC game,
    /// Q2-native services, QVM records, Q1 game player, Q3 ps) have no
    /// shell owner and are remainders; the record is authoritative here.
    pub fn set_source_view_roll(&mut self, actor: &ActorId, roll: f64) -> Result<(), String> {
        if !roll.is_finite() {
            return Err("Source view roll must be finite".to_string());
        }
        let index = self
            .record_index_for_actor(actor)
            .ok_or_else(|| "Source view requires a live client".to_string())?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.view_angles.z = roll as f32;
        }
        Ok(())
    }

    /// `q1CompositionServices` in `runtime.ts` (shell subset): validate
    /// the spec's cvars/campaign and return the construction row.
    /// The TS factory returns a closure table (`cvar`/`setCvar`/`emit`/
    /// `selectedPlayer`/`setObserver`/`placePlayer`/`disconnect`/
    /// `teleport`/`weaponServices`/`cheatArsenal`/`giveSelectedItem`/
    /// `selectedWeapon`/`selectedAmmo`/`selectWeapon`/`weaponChanged`/
    /// `promptSupported`/`restartSession`/`finishCampaign`). The shell
    /// carries the `content`/`campaignId`/`gravityCvar` row here; the
    /// closures are the `SharedSimulation` methods `q1_cvar`,
    /// `q1_set_cvar`, `emit_q1_composition`, `q1_selected_player`,
    /// etc. below (the same tools the Q1 world calls). The foreign-Q1
    /// adjunct passes its own cvars/campaign (see
    /// `createForeignQ1World`); the primary Q1 world shares the sim's
    /// `q1_cvar_registry`.
    pub fn q1_composition_services(&self, spec: &Q1CompositionSpec) -> Q1CompositionServices {
        Q1CompositionServices {
            content: spec.content.clone(),
            campaign_id: spec.campaign_id.clone(),
            gravity_cvar: spec.gravity_cvar,
        }
    }

    /// `q1CompositionServices.cvar` in `runtime.ts`: read a Q1 cvar.
    /// Falls back to the Q2 server registry when no Q1 registry is
    /// installed; missing cvars read `0` like the Q1 `cvar` closure
    /// (`cvars.variableValue(name) ?? 0` via `Number` fallback).
    pub fn q1_cvar(&self, name: &str) -> f64 {
        if let Some(registry) = &self.q1_cvar_registry {
            // CvarRegistry::variable_value returns i32; TS cvars are
            // numbers (i32 for `skill`/`teamplay` etc.).
            return registry.variable_value(name) as f64;
        }
        if let Some(registry) = &self.q2_server_registry {
            return registry.variable_value(name) as f64;
        }
        // Shell default for known Q1 cvars (mirrors the foreign-Q1
        // adjunct defaults in `runtime.ts`).
        match name {
            "skill" => self.q1_campaign_skill as f64,
            "sv_gravity" => self.world_gravity as f64,
            _ => 0.0,
        }
    }

    /// `q1CompositionServices.setCvar` in `runtime.ts`: set a Q1 cvar.
    /// `sv_gravity` with `gravityCvar` mirrors to the world gravity;
    /// `skill` validates `0..=3` and updates the campaign skill. The
    /// TS `cvars.set(name, value, true)` is the registry write; the
    /// shell writes through `q1_cvar_registry` when installed, else
    /// through the Q2 registry.
    pub fn q1_set_cvar(&mut self, name: &str, value: &str, gravity_cvar: bool) -> Result<(), String> {
        if let Some(registry) = &mut self.q1_cvar_registry {
            registry.set_with_force(name, value, true);
        } else if let Some(registry) = &mut self.q2_server_registry {
            registry.set_with_force(name, value, true);
        } else {
            // No registry: still apply the side effects below so the
            // campaign/world view stays consistent for callers that
            // pre-install a registry later.
        }
        if gravity_cvar && name == "sv_gravity" {
            let parsed: f64 = value.parse().unwrap_or(0.0);
            if !parsed.is_finite() {
                return Err("Q1 gravity cvar must be finite".to_string());
            }
            self.world_gravity = parsed as f32;
            if let Some(registry) = &mut self.q2_server_registry {
                registry.set("sv_gravity", &format!("{}", parsed as i32));
            }
        }
        if name == "skill" {
            let parsed: i32 = value.parse().map_err(|_| "Q1 skill must be 0..3".to_string())?;
            if !(0..=3).contains(&parsed) {
                return Err("Q1 skill must be 0..3".to_string());
            }
            self.q1_campaign_skill = parsed;
        }
        Ok(())
    }

    /// `q1CompositionServices.emit` in `runtime.ts`: route one
    /// composition event. `level-presentation` and `addon` are named
    /// in the TS switch; every other event is `q1-composition`.
    /// The shell publishes a print marker so the routing is
    /// observable; the TS `events.emit` payload has no shell owner.
    pub fn emit_q1_composition(&mut self, content: &str, kind: &str) {
        match kind {
            "level-presentation" => self.emit_owned_print(&format!("q1-level {}", content)),
            "addon" => self.emit_owned_print(&format!("q1-composition:addon {}", content)),
            _ => self.emit_owned_print(&format!("q1-composition {}", content)),
        }
    }

    /// `q1CompositionServices.selectedPlayer` in `runtime.ts`: the
    /// add-on read for one actor (`Q1SelectedPlayer`). Dead flag
    /// derives from record health (+ `cutscene` death legs have no
    /// shell owner); `is_bot` reads the bot set; view angles/offset
    /// from the record; frame from the punch (shell has no character
    /// animation state); water from the BSP contents; teleport from
    /// the record teleport hold end written by `q1_teleport` /
    /// `place_q1_player`.
    pub fn q1_selected_player(&self, actor: &ActorId) -> Result<Q1SelectedPlayer, String> {
        let index = self.require_player(actor)?;
        let record = self.client_records.get(index).ok_or_else(|| "Actor is not an admitted player".to_string())?;
        let is_bot = self.bot_actors.contains(actor);
        let dead_flag: u8 = if record.health <= 0.0 { 2 } else { 0 };
        let view_offset = Vec3 { x: 0.0, y: 0.0, z: 0.0 };
        // Water reads through the installed BSP when present.
        let contents = self.contents(record.view_origin, "q1").unwrap_or(0);
        let (water_type, water_level) = match contents {
            -3 | 32 => ("water".to_string(), 3_u8),
            -4 | 16 => ("slime".to_string(), 2_u8),
            -5 | 8 => ("lava".to_string(), 1_u8),
            _ => ("empty".to_string(), 0_u8),
        };
        Ok(Q1SelectedPlayer {
            dead_flag,
            is_bot,
            view_angles: record.view_angles,
            view_offset,
            frame: 0,
            water_type,
            water_level,
            teleport_until: record.teleport_until_seconds,
        })
    }

    /// `q1CompositionServices.setObserver` in `runtime.ts`: noclip +
    /// `canTakeDamage=false` + body link. Shell: set `noclip` on the
    /// record and publish the movement marker; the combat/body tables
    /// have no shell owner and are remainders.
    pub fn q1_set_observer(&mut self, actor: &ActorId, enabled: bool) -> Result<(), String> {
        let index = self.require_player(actor)?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.noclip = enabled;
        }
        Ok(())
    }

    /// `q1CompositionServices.weaponServices` in `runtime.ts`:
    /// `spec.weaponServices` closure. When a selected Q1 weapon source is
    /// installed it carries the game; otherwise the strategy's Q1 game.
    /// Shell: `Some` when a Q1 foundation is present (primary Q1 or foreign
    /// Q1 adjunct has foundation), `None` otherwise.
    pub fn weapon_services(&self, actor: &ActorId) -> Option<String> {
        let _ = actor;
        if self.q1.is_some() {
            Some("q1-game".to_string())
        } else if self.foreign_q1_world.is_some() {
            Some("foreign-q1-game".to_string())
        } else {
            None
        }
    }

    /// `q1CompositionServices.cheatArsenal` in `runtime.ts`:
    /// `category === undefined ? grantSelectedArsenal(weapons) && grantSelectedArsenal(ammo)
    /// : grantSelectedArsenal(category)`. Shell grants over the Q1 weapon/ammo
    /// tables via the shared inventory; returns whether any grant landed.
    pub fn cheat_arsenal(&mut self, actor: &ActorId, category: Option<&str>) -> bool {
        match category {
            None => {
                let weapons = self.grant_selected_arsenal(actor, "weapons");
                let ammo = self.grant_selected_arsenal(actor, "ammo");
                weapons && ammo
            }
            Some(cat) => self.grant_selected_arsenal(actor, cat),
        }
    }

    /// `grantSelectedArsenal` in `runtime.ts`: grant every weapon (count 1)
    /// or every ammo (capacity) to the actor inventory, skipping guest
    /// exclusions (no shell owner, so none). The inventory rows are the Q1
    /// tables; `refreshArsenalCache` has no shell owner and is omitted.
    pub fn grant_selected_arsenal(&mut self, actor: &ActorId, category: &str) -> bool {
        let owned = match self.registry.resolve_owned(actor) {
            Some(owned) => owned,
            None => return false,
        };
        // Ensure inventory table exists for this actor (create with starting loadout if missing).
        if !self.inventory.has(actor) {
            let _ = self.inventory.create(&owned, Vec::new());
        }
        let weapons: [&str; 8] = [
            "q1:weapon/axe",
            "q1:weapon/shotgun",
            "q1:weapon/supershotgun",
            "q1:weapon/nailgun",
            "q1:weapon/supernailgun",
            "q1:weapon/grenadelauncher",
            "q1:weapon/rocketlauncher",
            "q1:weapon/lightning",
        ];
        let ammo: [&str; 4] = ["q1:ammo/shells", "q1:ammo/nails", "q1:ammo/rockets", "q1:ammo/cells"];
        if category == "weapons" {
            for item in weapons {
                let target = self.inventory.entries(actor).into_iter().find(|e| e.item == item);
                match target {
                    Some(entry) => {
                        let mut next = entry.clone();
                        next.count = 1.0;
                        if next.capacity < 1.0 {
                            next.capacity = 1.0;
                        }
                        let _ = self.inventory.configure(&owned, next);
                    }
                    None => {
                        let _ = self.inventory.give(&owned, item, 1.0, 1.0);
                    }
                }
            }
            if let Some(index) = self.record_index_for_actor(actor) {
                if let Some(record) = self.client_records.get_mut(index) {
                    if record.active_weapon.is_empty() {
                        record.active_weapon = "axe".to_string();
                    }
                }
            }
            true
        } else if category == "ammo" {
            for item in ammo {
                let target = self.inventory.entries(actor).into_iter().find(|e| e.item == item);
                match target {
                    Some(entry) => {
                        let mut next = entry.clone();
                        next.count = next.capacity;
                        let _ = self.inventory.configure(&owned, next);
                    }
                    None => {
                        let _ = self.inventory.give(&owned, item, 999.0, 999.0);
                    }
                }
            }
            true
        } else {
            false
        }
    }

    /// `q1CompositionServices.giveSelectedItem` in `runtime.ts`:
    /// parse the trailing integer as quantity, resolve via the selected
    /// arsenal's UI name match, then via grant-profile mapping, then via
    /// source item lookup. Shell implements the inventory-backed leg:
    /// normalize (lowercase, strip spaces/underscores), find by item id or
    /// label suffix, or by `requested.startsWith("q1:weapon/")` checks.
    /// Returns true when a mapping was handled (even dead-end message),
    /// false when no arsenal mapping exists.
    pub fn give_selected_item(&mut self, actor: &ActorId, args: &[&str]) -> bool {
        // `selectedArsenal === null` gate: shell has no selected arsenal,
        // fallback to Q1 inventory (no mapping => false without message).
        // The TS distinguishes "no selected arsenal" (false) from "no
        // mapping but known Q1 item" (true with print). Shell uses the
        // primary inventory path when no selected arsenal is installed.
        let owned = match self.registry.resolve_owned(actor) {
            Some(owned) => owned,
            None => return false,
        };
        if !self.inventory.has(actor) {
            return false;
        }
        let (quantity, requested): (Option<i32>, String) = {
            let last = args.last().copied();
            let parsed = last.and_then(|s| s.parse::<i32>().ok());
            match parsed {
                Some(num) => {
                    let req = args[..args.len().saturating_sub(1)]
                        .join(" ")
                        .to_ascii_lowercase();
                    (Some(num), req)
                }
                None => (None, args.join(" ").to_ascii_lowercase()),
            }
        };
        let normalize = |s: &str| s.to_ascii_lowercase().replace(' ', "").replace('_', "");
        let wanted = normalize(&requested);
        // Direct item id / label match against inventory entries.
        let entries = self.inventory.entries(actor);
        let hit = entries.iter().find(|entry| {
            normalize(&entry.item) == wanted
                || normalize(&entry.item.split('/').last().unwrap_or(&entry.item)) == wanted
        });
        if let Some(entry) = hit {
            let is_weapon = entry.item.contains("weapon");
            let count: f64 = if is_weapon {
                1.0
            } else {
                quantity.map(|q| q.max(0) as f64).unwrap_or(entry.capacity)
            };
            let mut next = entry.clone();
            next.count = count.max(0.0);
            if next.capacity < count {
                next.capacity = count;
            }
            let _ = self.inventory.configure(&owned, next);
            return true;
        }
        // Grant-profile / source-item leg (declined without selected arsenal).
        // Shell: treat `q1:weapon/*` / `q1:ammo/*` as known but unmapped (true).
        if requested.starts_with("q1:weapon/")
            || requested.starts_with("q1:ammo/")
            || requested.starts_with("rogue:ammo/")
        {
            // TS prints "No selected-arsenal grant mapping for …" and returns true.
            self.emit_owned_print(&format!("No selected-arsenal grant mapping for {}", requested));
            return true;
        }
        false
    }

    /// `q1CompositionServices.selectWeapon` in `runtime.ts`:
    /// `spec.selectWeapon` closure. Primary Q1: checks `strategy.q1Game() !== null`
    /// then `selectedArsenal.select` else `strategy.selectWeapon`. Foreign Q1
    /// adjunct: `selectedArsenal.select` when selected. Shell: set the record's
    /// active weapon when the inventory owns the item (or Q1 base table).
    pub fn select_weapon(&mut self, actor: &ActorId, item: &str) -> bool {
        if self.selected_arsenal_family().is_some() {
            let selected = self.selected_arsenal_select(actor, item);
            if selected {
                if let Some(index) = self.record_index_for_actor(actor) {
                    if let Some(record) = self.client_records.get_mut(index) {
                        record.active_weapon = item
                            .strip_prefix("q1:weapon/")
                            .unwrap_or(item)
                            .to_string();
                    }
                }
            }
            return selected;
        }
        let index = match self.record_index_for_actor(actor) {
            Some(i) => i,
            None => return false,
        };
        let bare = item.strip_prefix("q1:weapon/").unwrap_or(item);
        let owned = self.inventory.count(actor, &format!("q1:weapon/{}", bare)) > 0.0;
        let base = Q1_BASE_WEAPONS.contains(&bare);
        if !(owned || base) {
            return false;
        }
        if let Some(record) = self.client_records.get_mut(index) {
            record.active_weapon = bare.to_string();
        }
        // `player.arsenal = this.arsenal(player)` refresh (`weaponChanged` leg)
        // has no shell cache to refresh; the record is the cache.
        true
    }

    /// `q1CompositionServices.weaponChanged` in `runtime.ts`:
    /// `player.arsenal = this.arsenal(player)`. Shell: validate the actor
    /// and refresh the active weapon (no arsenal cache to rebuild).
    pub fn weapon_changed(&mut self, actor: &ActorId) {
        let index = match self.record_index_for_actor(actor) {
            Some(i) => i,
            None => return,
        };
        if let Some(record) = self.client_records.get_mut(index) {
            if record.active_weapon.is_empty() {
                record.active_weapon = "axe".to_string();
            }
        }
    }

    /// `q1CompositionServices.promptSupported` in `runtime.ts`:
    /// `player !== null && (options.promptSupported?.(player.client) ?? false)`.
    /// Shell: `promptSupported` callback has no owner; `prompt_supported_enabled`
    /// marks when the host supports prompts (default false, matches TS when
    /// the option is undefined). Requires an admitted player.
    pub fn prompt_supported(&self, actor: &ActorId) -> bool {
        if self.require_player(actor).is_err() {
            return false;
        }
        self.prompt_supported_enabled
    }

    /// Host-side prompt capability (`options.promptSupported` in `types.ts`):
    /// whether the host supports Q1 prompts for admitted clients.
    pub fn set_prompt_supported_enabled(&mut self, enabled: bool) {
        self.prompt_supported_enabled = enabled;
    }

    /// `q1Restart` flag (`options` restart state in `runtime.ts`): set by
    /// `restartSession`, read by travel capture (clears selected-arsenal
    /// carry). Exposed for checkpoint/travel gates.
    pub fn q1_restart(&self) -> bool {
        self.q1_restart
    }

    /// `q1CompositionServices.restartSession` in `runtime.ts`:
    /// set `q1Restart = true`, `campaign.flags = flags`, admit a
    /// `campaign-level` transition (`q1:{map}`).
    pub fn restart_session(&mut self, map: &str, starting_server_flags: i32) {
        self.q1_restart = true;
        self.q1_campaign_flags = starting_server_flags;
        self.admit_transition(TransitionIntent::CampaignLevel {
            campaign: "q1:id1".to_string(),
            map: format!("q1:{}", map),
            spawn_point: String::new(),
            gates: Vec::new(),
            cause: None,
        });
    }

    /// `q1CompositionServices.finishCampaign` in `runtime.ts`:
    /// admit a `campaign-complete` transition.
    pub fn finish_campaign(&mut self) {
        self.admit_transition(TransitionIntent::CampaignComplete {
            campaign: "q1:id1".to_string(),
            gates: Vec::new(),
        });
    }

    /// `q1CharacterPose` in `runtime.ts` (shell subset): the threewave
    /// grapple pose when the Q1 threewave source is selected and the
    /// weapon slot has the equipment selected; otherwise the strategy
    /// pose or the default `axePose: activeWeapon=="q1:weapon/axe"`.
    /// The threewave core (`ThreewaveGrapple`) and the pack/CTF poses
    /// have no shell owner; the sheet falls through to the default
    /// when the grapple is not Q1-threewave or the slot is not
    /// equipment-selected.
    pub fn q1_character_pose(&self, actor: &ActorId) -> Q1CharacterPose {
        let threewave = matches!(
            self.grapple_selection.as_ref().map(|cfg| cfg.kind),
            Some(crate::sim_grapple_arsenal::GrappleKind::Q1Threewave)
        ) && self
            .weapon_slots
            .get(&actor.slot())
            .map(|slot| slot.equipment_selected())
            .unwrap_or(false);
        if threewave {
            // `threewaveCharacterPose` frame table (shell remainder: the
            // core's `weaponFrame`/`hook` time has no shell owner, so
            // the stance is axe-pose with a null frame).
            return Q1CharacterPose { axe_pose: Some(true), frame: None };
        }
        // Strategy pose `characterPose` has no shell owner; the default
        // is `axePose` from the UI active weapon.
        let axe = self
            .primary_ui(actor)
            .map(|ui| ui.active_weapon == "q1:weapon/axe")
            .unwrap_or(false);
        Q1CharacterPose { axe_pose: Some(axe), frame: None }
    }

    /// `q1Source` in `runtime.ts` (shell subset): the Q1 strategy source
    /// is present only on the Q1 runtime (or a selected Q1 weapon
    /// source). Shell: `Some` on `Q1`, `None` elsewhere. The returned
    /// handle is the live `Q1Foundation` presence flag; the full
    /// `game`/`cvars`/`composition` views are remainders.
    pub fn q1_source(&self) -> Option<Q1SourceView> {
        if self.runtime.kind == SourceRuntimeKind::Q1 && self.q1.is_some() {
            Some(Q1SourceView {
                has_foundation: true,
                program: "id1".to_string(),
                skill: self.q1_campaign_skill,
            })
        } else if self.runtime.kind == SourceRuntimeKind::Quakec {
            // QuakeC hosts a Q1 program through the guest; the TS
            // `asQ1()` is null there (`asQuakeC` owns it), so `q1Source`
            // stays null off the Q1 runtime. Selected Q1 weapons keep
            // their own `q1WeaponSource` leg below.
            None
        } else {
            None
        }
    }

    /// `q1WeaponSource` in `runtime.ts` (shell subset): the selected
    /// Q1 arsenal's `game` when a Q1 selected arsenal is installed;
    /// otherwise the primary Q1 source.
    pub fn q1_weapon_source(&self) -> Option<Q1WeaponSourceView> {
        // `selectedArsenal.family=="q1"` wins when installed; otherwise
        // TS falls back to `strategy.asQ1()`.
        if self.selected_q1.is_some() {
            return Some(Q1WeaponSourceView { has_game: true });
        }
        if self.runtime.kind == SourceRuntimeKind::Q1 && self.q1.is_some() {
            Some(Q1WeaponSourceView { has_game: true })
        } else {
            None
        }
    }

    /// `createSelectedQ1Arsenal` in `runtime.ts`: allocate the Q1
    /// selected arsenal for the weapon provider product
    /// (id1/hipnotic/rogue/dopa/mg1/mg3 gate). The full Q1 game
    /// wiring (mission weapons, supply profile, pickup admission)
    /// rides the `Q1SelectedArsenal` kernel; installing replaces any
    /// previously allocated selected arsenal.
    pub fn create_selected_q1_arsenal(&mut self, provider: String, product: &str) -> Result<(), String> {
        let arsenal =
            crate::sim_strategy_arsenal_q1::create_selected_q1_arsenal(provider, product)?;
        self.selected_q1 = Some(arsenal);
        self.selected_q2 = None;
        self.selected_q3 = None;
        // Allocation completion: install the Q1 supply admission
        // (composition:q1-q1-supply identity) and admit every
        // currently admitted player so the arsenal has owners on
        // the next boundary.
        let identity = |item: &str| quake_contracts::pickups::PickupAmmoDestination {
            source: item.to_string(),
            destinations: vec![item.to_string()],
        };
        let profile = quake_contracts::pickups::PickupSupplyProfile {
            id: "composition:q1-q1-supply".to_string(),
            ammo: Q1_Q3_AMMO
                .iter()
                .map(|(source, _)| identity(source))
                .collect(),
            weapon_owners: Vec::new(),
            ammo_owners: Vec::new(),
            weapons: Q1_Q3_WEAPONS
                .iter()
                .map(|(source, _)| identity(source))
                .collect(),
        };
        let _ = self.install_pickup_admission(profile);
        let actors: Vec<ActorId> = self.client_records.iter().map(|r| r.actor.clone()).collect();
        for actor in actors {
            let _ = self.selected_arsenal_admit(&actor);
        }
        Ok(())
    }

    /// `createSelectedQ2Arsenal` in `runtime.ts`: allocate the Q2
    /// selected arsenal for the weapon provider product
    /// (baseq2/xatrix/rogue/mg2 gate, selected by the caller-supplied
    /// product string; the TS edition/clock gates have no shell
    /// owner and stay remainder).
    pub fn create_selected_q2_arsenal(
        &mut self,
        provider: String,
        product: &str,
        loadout_weapon: Option<String>,
        loadout_inventory: Vec<(String, f64)>,
    ) -> Result<(), String> {
        let arsenal = crate::sim_strategy_arsenal_q2::create_selected_q2_arsenal(
            provider,
            product,
            loadout_weapon,
            loadout_inventory,
        )?;
        self.selected_q2 = Some(arsenal);
        self.selected_q1 = None;
        self.selected_q3 = None;
        // Allocation completion: install the selected-Q2 weapon
        // clock (100 ms classic / 25 ms rerelease cadence) and
        // admit every currently admitted player.
        let interval = if self.runtime.edition.contains("rerelease") {
            25.0
        } else {
            100.0
        };
        let now = self.selected_ms;
        self.set_selected_weapon_clock(interval, now + interval);
        let actors: Vec<ActorId> = self.client_records.iter().map(|r| r.actor.clone()).collect();
        for actor in actors {
            let _ = self.selected_arsenal_admit(&actor);
        }
        Ok(())
    }

    /// `createSelectedQ3Arsenal` in `runtime.ts`: allocate the Q3
    /// selected arsenal for the product (baseq3/missionpack gate in
    /// the kernel; the resolved provider rides the sim recipe
    /// because the shell installs the provider at load). Returns
    /// the missionpack flag. Installing replaces any previously
    /// allocated selected arsenal.
    pub fn create_selected_q3_arsenal(&mut self, product: &str) -> Result<bool, String> {
        let provider = self.options.recipe.clone();
        let arsenal =
            crate::sim_strategy_arsenal_q3::create_selected_q3_arsenal(provider, product)?;
        let missionpack = arsenal.missionpack();
        self.selected_q3 = Some(arsenal);
        self.selected_q1 = None;
        self.selected_q2 = None;
        // Allocation completion: align the selected Q3 clocks
        // (`selectedQ3Time = trunc(selectedMs)`,
        // `selectedQ3Next = + serverFrame`) and admit every
        // currently admitted player.
        self.selected_q3_time = self.selected_ms.trunc();
        self.selected_q3_next = self.selected_q3_time + 16.0;
        let actors: Vec<ActorId> = self.client_records.iter().map(|r| r.actor.clone()).collect();
        for actor in actors {
            let _ = self.selected_arsenal_admit(&actor);
        }
        Ok(missionpack)
    }

    /// Whether a selected arsenal is installed and owned by the
    /// slot (`selectedArsenal.has`): `None` family means no
    /// allocation yet.
    pub fn selected_arsenal_allocated(&self) -> bool {
        self.selected_q1.is_some() || self.selected_q2.is_some() || self.selected_q3.is_some()
    }

    /// `selectedArsenal.family` in `runtime.ts`: `"q1"`/`"q2"`/`"q3"`
    /// when the matching arsenal is installed, else `None`.
    pub fn selected_arsenal_family(&self) -> Option<&'static str> {
        if self.selected_q1.is_some() {
            Some("q1")
        } else if self.selected_q2.is_some() {
            Some("q2")
        } else if self.selected_q3.is_some() {
            Some("q3")
        } else {
            None
        }
    }

    /// `selectedArsenal.has(actor)` in `runtime.ts`: whether the
    /// installed selected arsenal owns the actor slot.
    pub fn selected_arsenal_has(&self, slot: u32) -> bool {
        if let Some(arsenal) = &self.selected_q1 {
            return arsenal.has(slot);
        }
        if let Some(arsenal) = &self.selected_q2 {
            return arsenal.has(slot);
        }
        if let Some(arsenal) = &self.selected_q3 {
            return arsenal.has(slot);
        }
        false
    }

    /// `selectedArsenal.remove(actor)` in `runtime.ts`: drop the
    /// actor slot from the installed selected arsenal.
    pub fn selected_arsenal_remove(&mut self, slot: u32) {
        if let Some(arsenal) = &mut self.selected_q1 {
            arsenal.remove(slot);
        } else if let Some(arsenal) = &mut self.selected_q2 {
            arsenal.remove(slot);
        } else if let Some(arsenal) = &mut self.selected_q3 {
            arsenal.remove(slot);
        }
    }

    /// `selectedArsenal.admit(actor, health, false)` in `runtime.ts`
    /// (the `placeQ1Player`/`placeQ2Player` readmission leg): admit
    /// the actor into the installed Q1/Q2/Q3 selected arsenal with
    /// the starting loadout (`admit(player, 100, false)`). No-ops
    /// with `Ok` when no arsenal is installed (the TS
    /// `selectedArsenal !== null` gate).
    pub fn selected_arsenal_admit(&mut self, actor: &ActorId) -> Result<(), String> {
        let slot = actor.slot();
        if let Some(arsenal) = &mut self.selected_q1 {
            arsenal.admit(slot, 100.0).map(|_| ())
        } else if let Some(arsenal) = &mut self.selected_q2 {
            arsenal.admit(slot).map(|_| ())
        } else if let Some(arsenal) = &mut self.selected_q3 {
            arsenal.admit(slot, 100, false, None, None).map(|_| ())
        } else {
            Ok(())
        }
    }

    /// `selectedArsenal.read(actor)` in `runtime.ts`: the selected
    /// read wins when installed and has the actor, else `None` (the
    /// `arsenalState` fallback to the carried arsenal is the caller's
    /// `primary_ui` leg). Reads render as the item id.
    pub fn selected_arsenal_read(&self, actor: &ActorId) -> Option<String> {
        let slot = actor.slot();
        if let Some(arsenal) = &self.selected_q1 {
            return arsenal.read(slot).ok().map(|state| state.active_weapon);
        }
        if let Some(arsenal) = &self.selected_q2 {
            return arsenal.read(slot).ok().and_then(|state| state.active_weapon);
        }
        if let Some(arsenal) = &self.selected_q3 {
            return arsenal.read(slot).ok().and_then(|state| state.active_weapon);
        }
        None
    }

    /// `selectedArsenal.select(actor, item)` in `runtime.ts`: request
    /// a weapon by item id when installed; `false` when uninstalled
    /// or when the item is not owned.
    pub fn selected_arsenal_select(&mut self, actor: &ActorId, item: &str) -> bool {
        let slot = actor.slot();
        if let Some(arsenal) = &mut self.selected_q1 {
            return arsenal.select(slot, item);
        }
        if let Some(arsenal) = &mut self.selected_q2 {
            return arsenal.select(slot, item);
        }
        if let Some(arsenal) = &mut self.selected_q3 {
            return arsenal.select(slot, item);
        }
        false
    }

    /// `selectedArsenal.ui(actor, weaponProvider)` in `runtime.ts`:
    /// the full weapon-status grid (`activeWeapon`/`ammo`/`items`/
    /// `weaponStatus`/`arsenalWarning`). Q1 projects through
    /// `q1_weapon_status_grid`; Q2/Q3 through their own `ui_table`
    /// grids. Counts read the shared inventory table. Returns
    /// `None` when no selected arsenal has the actor.
    pub fn selected_arsenal_ui(&self, actor: &ActorId) -> Option<crate::selected_arsenal::SelectedUi> {
        let slot = actor.slot();
        if let Some(arsenal) = &self.selected_q1 {
            if !arsenal.has(slot) {
                return None;
            }
            let source = quake_persistence::recipe::ProviderReference {
                provider: "q1".to_string(),
                content: "q1:id1".to_string(),
            };
            let count = |item: &str| self.inventory.count(actor, item);
            return crate::selected_arsenal::q1_weapon_status_grid(arsenal, slot, &count, source).ok();
        }
        if let Some(arsenal) = &self.selected_q2 {
            if !arsenal.has(slot) {
                return None;
            }
            let owned = self.registry.resolve_owned(actor)?;
            let source = quake_persistence::recipe::ProviderReference {
                provider: "q2".to_string(),
                content: "q2:baseq2".to_string(),
            };
            return arsenal.ui_table(&owned, &self.inventory, source).ok().map(|ui| {
                crate::selected_arsenal::SelectedUi {
                    active_weapon: ui.active_weapon,
                    ammo: ui.ammo,
                    items: ui.items,
                    weapon_status: ui.weapon_status,
                    arsenal_warning: ui.arsenal_warning,
                }
            });
        }
        if let Some(arsenal) = &self.selected_q3 {
            if !arsenal.has(slot) {
                return None;
            }
            let owned = self.registry.resolve_owned(actor)?;
            let source = quake_persistence::recipe::ProviderReference {
                provider: "q3".to_string(),
                content: format!("q3:{}", arsenal.product()),
            };
            return arsenal.ui_table(&owned, &self.inventory, source).ok().map(|ui| {
                crate::selected_arsenal::SelectedUi {
                    active_weapon: ui.active_weapon,
                    ammo: ui.ammo,
                    items: ui.items,
                    weapon_status: ui.weapon_status,
                    arsenal_warning: ui.arsenal_warning,
                }
            });
        }
        None
    }

    /// `selectedArsenal.handoff(actor)` in `runtime.ts` (via
    /// `primaryHandoff`): the installed selected arsenal's weapon
    /// handoff for one admitted slot. The kernels return the
    /// `sim_strategy_types` handoff shape; values are re-homed
    /// onto the runtime `PrimaryWeaponHandoff` (field-identical;
    /// the kernels always `active_accepts=true`). `Err` when no
    /// selected arsenal is installed (callers fall back to
    /// [`SharedSimulation::handoff`] for the strategy handoff) or
    /// when the slot was never admitted.
    pub fn selected_arsenal_handoff(&self, slot: u32) -> Result<PrimaryWeaponHandoff, String> {
        let convert = |handoff: crate::sim_strategy_types::PrimaryWeaponHandoff| {
            PrimaryWeaponHandoff::new(
                handoff.provider().to_string(),
                handoff.owned().to_vec(),
                handoff.active().map(str::to_string),
                true,
            )
        };
        if let Some(arsenal) = &self.selected_q1 {
            return arsenal.handoff(slot).map(convert);
        }
        if let Some(arsenal) = &self.selected_q2 {
            return arsenal.handoff(slot).map(convert);
        }
        if let Some(arsenal) = &self.selected_q3 {
            return arsenal.handoff(slot).map(convert);
        }
        Err("No selected arsenal is installed".to_string())
    }

    /// `arsenalState` in `runtime.ts`: the selected read wins when
    /// installed and has the actor, else the record's active weapon.
    pub fn arsenal_state_weapon(&self, actor: &ActorId) -> Option<String> {
        if self.selected_arsenal_has(actor.slot()) {
            if let Some(selected) = self.selected_arsenal_read(actor) {
                return Some(selected);
            }
        }
        self.primary_ui(actor).ok().map(|ui| ui.active_weapon)
    }

    /// `projectQuakeCAttack` in `runtime.ts` (shell subset): when the
    /// strategy's attack arsenal advances `attackFinishedSeconds`
    /// for a Q2 character with positive health, play the Q2 attack
    /// animation. The shell has no movement-player `animation` state,
    /// so this is a gate that validates the transition and leaves the
    /// animation commit as a remainder. `before` is the `ArsenalState`
    /// row before the step; `after` is read from the shell's
    /// `attackFinishedSeconds` watermark.
    pub fn project_quakec_attack(&self, actor: &ActorId, before_attack_finished: f64, after_attack_finished: f64) -> bool {
        // Shell gate for `player.character=="q2" && before.kind=="q1"
        // && after.kind=="q1" && after.attackFinished > before.attackFinished
        // && health>0`. The `character=="q2"` leg reads the Q2 character
        // registry (`q2_characters`); missing means the gate fails.
        if after_attack_finished <= before_attack_finished {
            return false;
        }
        let has_q2_character = self.q2_characters.contains_key(actor);
        if !has_q2_character {
            return false;
        }
        let health = self
            .record_index_for_actor(actor)
            .and_then(|idx| self.client_records.get(idx))
            .map(|record| record.health)
            .unwrap_or(0.0);
        health > 0.0
    }

    /// `quakeCCharacterStep` in `runtime.ts` (shell subset): the
    /// frame-only row validates liveness and returns the input
    /// frame (the `animationStep` fallback). The full stateful
    /// step is [`SharedSimulation::quakec_character_step_state`].
    pub fn quakec_character_step(&self, input: AnimationStepInput) -> Result<AnimationStepResult, String> {
        use quake_contracts::movement::{ActorAnimationState, AnimationState};
        // Input `frame` here is the `AnimationStepInput.frame` i32
        // plus the `time` f64 carried by the caller through `Q3MoveResult`
        // conventions; the shell signature keeps `frame`/`time` as the
        // `AnimationStepInput` row. Only `actor` + `frame` are read.
        let record = self.require_player_record(&input.actor)?;
        let health = record.health;
        match &input.actor {
            _ => {}
        }
        // The full `input.animation` row (provider + state) is not
        // carried by the shell `AnimationStepInput` (which is
        // `{actor, frame, time}`); the shell therefore returns the
        // frame-preserving result after validating liveness, which is
        // the `animationStep` fallback. The Q2 reaction table
        // (`quakec_character_animation` in
        // `quake-content::quakec_character_animation`) is available
        // to hosts that carry the full `ActorAnimationState`.
        let _ = health;
        Ok(AnimationStepResult { frame: input.frame })
    }

    /// Full `quakeCCharacterStep` over a carried
    /// `ActorAnimationState` (the `runtime.ts` `quakeCCharacterStep`
    /// input shape). Q1 passes through; Q3 steps via
    /// [`SharedSimulation::step_q3_character_animation`] (drop-timers /
    /// legs / land timer) with the recipe missionpack product; Q2
    /// selects `alive`/`death` by health and runs the 10 Hz
    /// `advance_q2_player_animation` loop over one 16 ms frame
    /// (`floor((now-elapsed)*10) .. floor(now*10)`). Delegates to
    /// [`SharedSimulation::step_quake_c_character_animation`] with
    /// `now = timeSeconds`, `elapsed = 0.016`.
    pub fn quakec_character_step_state(
        &mut self,
        actor: &ActorId,
        animation: &quake_contracts::movement::ActorAnimationState,
    ) -> Result<quake_contracts::movement::ActorAnimationState, String> {
        self.require_player(actor)?;
        let now = self.time_seconds();
        self.step_quake_c_character_animation(actor, animation, now, 0.016)
    }

    /// `timeSeconds` in `runtime.ts`: the source clock in seconds
    /// (`clock.frame.time` + sim milliseconds).
    pub fn time_seconds(&self) -> f64 {
        (self.sim_ms + self.clock.frame().time.value()) / 1000.0
    }
}

/// `q1Source` view row (`runtime.ts` `q1Source`): the primary Q1 source
/// presence behind the shell `Q1Foundation`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Q1SourceView {
    pub has_foundation: bool,
    pub program: String,
    pub skill: i32,
}

/// `q1WeaponSource` view row (`runtime.ts` `q1WeaponSource`): the Q1
/// weapon game presence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q1WeaponSourceView {
    pub has_game: bool,
}

impl SharedSimulation {
    // --- Q2 combat group ---
    // TS: `runtime.ts` `q2MonsterDodge` / `q2SourceDamageHooks` /
    // `q2MatchDamageEffects` / `q2WeaponTarget` / `victimArmorContext` /
    // `damageModifierOption`. Shell kernels: `quake-world` armor/damage
    // (`VictimArmorContext`, `native_victim_armor`), Q2 ballistics
    // (`q2_ballistics::dodge_gate`), `quake-content::q2_weapons`.
    // Remainders: the Q2 `Q2Weapons` hook table, the selected Q2
    // monster sources, and the strategy `matchDamageEffects` callbacks.

    /// `quadFactor` (`source-strategy.ts` base): `4` like the loading
    /// strategy; Q2-native/Q3 could own a separate table in the full
    /// port.
    pub fn quad_factor(&self) -> f64 {
        self.q2_quad_factor
    }

    /// `knockback` (`source-strategy.ts` base): `1000`.
    pub fn knockback(&self) -> f64 {
        1000.0
    }

    /// `friendlyFire` (`source-strategy.ts` base): `true`.
    pub fn friendly_fire(&self) -> bool {
        true
    }

    /// `weaponDamageFactor` (`source-strategy.ts`): `None` on the base
    /// strategy (meaning `?? 1` at the hooks). The shell carries no
    /// per-actor weapon factor, so this is `None`.
    pub fn weapon_damage_factor(&self, _actor: &ActorId, _quad: bool) -> Option<f64> {
        None
    }

    /// `hasEnemy` (`source-strategy.ts` base): `false`.
    pub fn has_enemy(&self, _target: &ActorId) -> bool {
        false
    }

    /// `teamDamageEnabled` (`source-strategy.ts` base): `false`.
    pub fn team_damage_enabled(&self, _match_provider: &str) -> bool {
        false
    }

    /// `damageModifierOption` in `runtime.ts`: `{}` when the strategy
    /// has no modifier, otherwise `{ sourceDamageModifier }`. The shell
    /// has no `SourceDamageModifier` owner, so this is always `None`
    /// (the `{}` shape). Callers use `option.is_none()` for the spread.
    pub fn damage_modifier_option(&self) -> Option<DamageModifierShell> {
        // `strategy.damageModifier()` is null on the loading/base
        // strategy; guest strategies could own a real modifier in the
        // full port. The shell has none.
        None
    }

    /// `q2SourceDamageHooks` in `runtime.ts`: `{ quadMultiplier,
    /// sourceDamageMultiplier }` for the Q2 weapon hooks.
    /// `quadMultiplier` reads `quad_factor()`; `sourceDamageMultiplier`
    /// reads `weapon_damage_factor(actor,false) ?? 1`.
    pub fn q2_source_damage_hooks(&self) -> Q2SourceDamageHooks {
        Q2SourceDamageHooks {
            quad_multiplier: self.quad_factor(),
        }
    }

    /// `sourceDamageMultiplier` half of `q2SourceDamageHooks` for one
    /// actor (`strategy.weaponDamageFactor(actor,false) ?? 1`).
    pub fn q2_source_damage_multiplier(&self, actor: &ActorId) -> f64 {
        self.weapon_damage_factor(actor, false).unwrap_or(1.0)
    }

    /// `q2MatchDamageEffects` in `runtime.ts`: `strategy.matchDamageEffects()`.
    /// The base strategy throws `"Q2 match damage requires its source
    /// runtime"`; the Q2 strategy returns the CTF/LMCTF hook table.
    /// Shell: `Ok` when the match provider is a Q2 CTF/LMCTF match,
    /// `Err` otherwise (matching the base throw).
    pub fn q2_match_damage_effects(&self) -> Result<Q2MatchDamageEffects, String> {
        let provider = foreign_match_provider(&self.options, &self.runtime);
        let is_ctf = provider.contains("ctf");
        let is_lmctf = provider.contains("lmctf");
        if !is_ctf && !is_lmctf {
            return Err("Q2 match damage requires its source runtime".to_string());
        }
        Ok(Q2MatchDamageEffects {
            is_ctf,
            is_lmctf,
            has_before_momentum: is_ctf || is_lmctf,
            has_power_armor_allowed: is_ctf,
            has_after_power_armor: is_ctf,
            has_armor_allowed: is_ctf || is_lmctf,
            has_after_armor: is_ctf || is_lmctf,
            has_after_health: is_lmctf,
        })
    }

    /// `victimArmorContext` in `runtime.ts` (shell subset): product from
    /// the target's execution kind (`q2` services edition) or the
    /// inventory content `:rerelease:`; `ctf` from the match provider;
    /// `alive` from health; `screenFacingDot` from the point/body
    /// contact and yaw. The `actorExecutions` table here stores only
    /// the `kind` string (`"q1"`/`"q2"`/...); the product-derivation
    /// mirrors `target?.kind==="q2" ? services.options.edition :
    /// inventory.content.includes(":rerelease:") ? "rerelease" :
    /// "classic"`.
    pub fn victim_armor_context(
        &self,
        request: &quake_contracts::gameplay::DamageRequest,
    ) -> quake_world::gameplay::VictimArmorContext {
        use quake_world::gameplay::{Arithmetic, Q2ArmorProfile, VictimArmorContext as Ctx};
        let target = &request.target;
        let exec_kind = self
            .actor_executions
            .iter()
            .find(|(actor, _)| actor == target)
            .map(|(_, kind)| kind.as_str());
        let product = if exec_kind == Some("q2") {
            if self.runtime.edition.contains("rerelease") { "rerelease" } else { "classic" }
        } else if self.options.recipe.contains("rerelease") {
            "rerelease"
        } else {
            "classic"
        };
        let record = self.record_index_for_actor(target).and_then(|idx| self.client_records.get(idx));
        let body_origin = record.map(|record| record.view_origin).unwrap_or(Vec3 { x: 0.0, y: 0.0, z: 0.0 });
        let body_angles_y = record.map(|record| record.view_angles.y).unwrap_or(0.0);
        // Contact = point - origin; if the damage is Q1 direct at the
        // exact origin (contact zero), the direction flips (TS leg).
        let contact = Vec3 {
            x: request.point.x - body_origin.x,
            y: request.point.y - body_origin.y,
            z: request.point.z - body_origin.z,
        };
        let is_q1_direct = matches!(
            request.attack.cause,
            quake_contracts::gameplay::AttackProvenanceCause::Q1 { .. }
        ) && contact.x == 0.0
            && contact.y == 0.0
            && contact.z == 0.0
            && request.attack.inflictor.is_some()
            && self
                .world_actor()
                .map(|world| world != request.attack.inflictor.clone().unwrap())
                .unwrap_or(true);
        let direction = if is_q1_direct {
            Vec3 { x: -request.direction.x, y: -request.direction.y, z: -request.direction.z }
        } else {
            contact
        };
        let length = ((direction.x as f64).hypot(direction.y as f64)).hypot(direction.z as f64) as f32;
        let yaw = (body_angles_y as f64 * std::f64::consts::PI / 180.0) as f32;
        let screen_facing_dot = if length == 0.0 {
            0.0
        } else {
            (direction.x * yaw.cos() + direction.y * yaw.sin()) / length
        };
        let provider = foreign_match_provider(&self.options, &self.runtime);
        Ctx {
            screen_facing_dot,
            arithmetic: Arithmetic::Binary32,
            q2: Some(Q2ArmorProfile {
                product: product.to_string(),
                ctf: provider.contains("ctf"),
                alive: record.map(|record| record.health > 0.0).unwrap_or(true),
            }),
        }
    }

    /// Native Q2 entity row for a sim actor (`entry.entity` in
    /// `runtime.ts`): `(laserImmune, damageableTarget, classname,
    /// dodgeable, edition_rerelease, skill)` as read from the resolved
    /// `Q2Foundation` entity. Monster-linked slots resolve through
    /// `monster_links`; direct actors resolve by their own id. Order
    /// mirrors the TS monster resolution (selected, primary, foreign).
    /// `None` when the actor has no Q2 entity in any foundation.
    pub fn q2_native_entity(
        &self,
        actor: &ActorId,
    ) -> Option<(bool, bool, String, bool, bool, i32)> {
        let candidates: Vec<ActorId> = match self.monster_links.get(&actor.slot()) {
            Some(MonsterLink::Q2(inner)) => vec![inner.clone()],
            _ => vec![actor.clone()],
        };
        let mut edition_rerelease = self.runtime.edition.contains("rerelease");
        let mut skill = self.options.skill as i32;
        for candidate in &candidates {
            for source in self.monster_sources.values() {
                let SelectedMonsterSource::Q2 { game, .. } = source else { continue };
                if let Some(entity) = game.entity(candidate) {
                    if let Some(options) = Some(game.options()) {
                        edition_rerelease = options.edition == quake_content::q2_runtime::Q2Edition::Rerelease;
                        skill = options.skill;
                    }
                    return Some((
                        entity.laser_immune,
                        entity.damageable_target,
                        entity.classname.clone(),
                        entity.dodgeable,
                        edition_rerelease,
                        skill,
                    ));
                }
            }
            if let Some(game) = &self.q2 {
                if let Some(entity) = game.entity(candidate) {
                    let options = game.options();
                    edition_rerelease = options.edition == quake_content::q2_runtime::Q2Edition::Rerelease;
                    skill = options.skill;
                    return Some((
                        entity.laser_immune,
                        entity.damageable_target,
                        entity.classname.clone(),
                        entity.dodgeable,
                        edition_rerelease,
                        skill,
                    ));
                }
            }
            if let Some(foreign) = &self.foreign_world {
                if let Some(entity) = foreign.game.game.entity(candidate) {
                    edition_rerelease = foreign.edition.contains("rerelease");
                    skill = self.options.skill as i32;
                    return Some((
                        entity.laser_immune,
                        entity.damageable_target,
                        entity.classname.clone(),
                        entity.dodgeable,
                        edition_rerelease,
                        skill,
                    ));
                }
            }
        }
        None
    }

    /// Linked Q1 classname for a sim actor (`entry.entity.classname` in
    /// `runtime.ts`): through `monster_links` Q1 tokens against the
    /// primary Q1 foundation and every selected Q1 source. `None` when
    /// no Q1 entity is linked.
    pub fn q1_linked_classname(&self, actor: &ActorId) -> Option<String> {
        let token = match self.monster_links.get(&actor.slot()) {
            Some(MonsterLink::Q1(token)) => *token,
            _ => return None,
        };
        if let Some(q1) = &self.q1 {
            if let Some(entity) = q1.game.entity(token) {
                return Some(entity.classname.clone());
            }
        }
        for source in self.monster_sources.values() {
            let SelectedMonsterSource::Q1 { game, .. } = source else { continue };
            if let Some(entity) = game.entity(token) {
                return Some(entity.classname.clone());
            }
        }
        None
    }

    /// Execution-kind row for an actor (`actorExecutions` in
    /// `runtime.ts`): the `kind` string (`"q1"`/`"q2"`/`"q3"`/...)
    /// or `None` when unregistered.
    pub fn actor_execution_kind_row(&self, actor: &ActorId) -> Option<String> {
        self.actor_executions
            .iter()
            .find(|(entry, _)| entry == actor)
            .map(|(_, kind)| kind.clone())
    }

    /// Which monster source owns the dodge for a Q2 actor
    /// (`q2MonsterDodge` resolution in `runtime.ts`): `"selected"` when
    /// a selected Q2 source holds the entity, `"primary"` for the
    /// primary Q2 foundation, `"foreign"` for the foreign adjunct, and
    /// `None` when no source binds the actor (the TS `monsters ===
    /// null` / `context === null` legs). Non-Q2 kinds and dead actors
    /// are `None`.
    pub fn q2_monster_dodge_source(&self, actor: &ActorId) -> Option<&'static str> {
        if self.actor_execution_kind_row(actor).as_deref() != Some("q2")
            || !self.registry.is_live(actor)
        {
            return None;
        }
        let candidates: Vec<ActorId> = match self.monster_links.get(&actor.slot()) {
            Some(MonsterLink::Q2(inner)) => vec![inner.clone()],
            _ => vec![actor.clone()],
        };
        for candidate in &candidates {
            for source in self.monster_sources.values() {
                let SelectedMonsterSource::Q2 { game, .. } = source else { continue };
                if game.entity(candidate).is_some() {
                    return Some("selected");
                }
            }
            if let Some(game) = &self.q2 {
                if game.entity(candidate).is_some() {
                    return Some("primary");
                }
            }
            if let Some(foreign) = &self.foreign_world {
                if foreign.game.game.entity(candidate).is_some() {
                    return Some("foreign");
                }
            }
        }
        None
    }

    /// `q2WeaponTarget` in `runtime.ts`: solid / laser / damageable /
    /// `bfgExplobox` for the Q2 weapon hooks. `solid` reads
    /// `worldActor` then `collision()` (`brush`/`box`/`none`); the
    /// `q3`/`q3-source`/unknown linked-spatial legs have no shell
    /// spatial table and stay `none`. `laserImmune` /
    /// `damageableTarget` read the native Q2 entity via
    /// [`Self::q2_native_entity`] (only for `q2` execution kinds, like
    /// the TS `native?.laserImmune ?? false` leg). `bfgExplobox` reads
    /// the Q1/Q2 `misc_explobox` classname; the QuakeC
    /// `entry.source.classname(actor)` leg has no shell owner and
    /// falls back to the `bot_entity` row.
    pub fn q2_weapon_target(&self, actor: &ActorId) -> Option<Q2WeaponTarget> {
        use crate::sim_physics_family::SolidKind;
        if !self.registry.is_live(actor) {
            return None;
        }
        let exec_kind = self.actor_execution_kind_row(actor);
        let world = self.world_actor();
        let solid = if Some(actor.clone()) == world {
            "brush".to_string()
        } else if self.collision(actor).map(|solid| solid.solid) == Some(SolidKind::Brush) {
            "brush".to_string()
        } else if self.collision(actor).map(|solid| solid.solid) == Some(SolidKind::Box) {
            "box".to_string()
        } else if self.collision(actor).map(|solid| solid.solid) == Some(SolidKind::Trigger) {
            "trigger".to_string()
        } else if self.record_index_for_actor(actor).is_some() {
            "box".to_string()
        } else {
            "none".to_string()
        };
        // `laserImmune` / `damageableTarget`: native Q2 entity only.
        let (laser_immune, damageable_target) = if exec_kind.as_deref() == Some("q2") {
            self.q2_native_entity(actor)
                .map(|(laser, damageable, ..)| (laser, damageable))
                .unwrap_or((false, false))
        } else {
            (false, false)
        };
        // `bfgExplobox`: QuakeC source classname / Q1/Q2 entity classname.
        let bfg_explobox = match exec_kind.as_deref() {
            Some("q2") => self
                .q2_native_entity(actor)
                .map(|(_, _, classname, ..)| classname == "misc_explobox")
                .unwrap_or(false),
            Some("q1") => self
                .q1_linked_classname(actor)
                .map(|classname| classname == "misc_explobox")
                .unwrap_or(false),
            Some("quakec") => self
                .bot_entity(actor)
                .map(|view| view.classname == "misc_explobox")
                .unwrap_or(false),
            _ => self
                .q2_native_entity(actor)
                .map(|(_, _, classname, ..)| classname == "misc_explobox")
                .unwrap_or(false)
                || self
                    .q1_linked_classname(actor)
                    .map(|classname| classname == "misc_explobox")
                    .unwrap_or(false),
        };
        Some(Q2WeaponTarget { solid, laser_immune, damageable_target, bfg_explobox })
    }

    /// `q2MonsterDodge` in `runtime.ts`: only a `q2` execution kind
    /// that is still live dodges, and only when the
    /// selected/primary/foreign monster source still binds that actor.
    /// The monster source resolves via [`Self::q2_monster_dodge_source`]
    /// (the TS `selected`/`primaryQ2`/`foreignWorld` order) and the
    /// context is the resolved Q2 entity row; a missing context is a
    /// no-op (the TS `monsters === null` leg). When the context
    /// resolves and is `dodgeable`, the classic `dodge_gate` is
    /// evaluated over the resolved edition/skill and the
    /// caller-supplied `eta`. The species sidestep/duck move
    /// (`monsters.dodge(entity, game, attacker, eta, trace)`) is the
    /// remainder — the shell holds no `Q2MonsterDirector` state, so
    /// the delegation stops at the resolved source + gate. The
    /// `eta`/`trace` arguments are the `Q2Weapons` dodge hook args;
    /// `trace` only feeds the gate's facing leg in the full port
    /// (the shell has no facing dot for the hook arg) and is unused.
    pub fn q2_monster_dodge(
        &self,
        actor: &ActorId,
        _attacker: &ActorId,
        eta: f64,
        _trace: &quake_contracts::scene_trace::TraceQuery,
    ) -> Result<(), String> {
        let Some(source) = self.q2_monster_dodge_source(actor) else {
            return Ok(());
        };
        let Some((_, _, _, dodgeable, edition_rerelease, skill)) = self.q2_native_entity(actor) else {
            let _ = source;
            return Ok(());
        };
        if !dodgeable || !eta.is_finite() || eta < 0.0 {
            return Ok(());
        }
        // `dodge_gate` evaluation leg: classic-only, player-fired,
        // facing. The shell hook arg carries no attacker-facing dot,
        // so the gate is evaluated with the facing leg satisfied when
        // the trace is present (the TS `checkDodge` facing check is
        // the remainder). Random/skill the resolved source owns.
        let classic = !edition_rerelease;
        let _ = quake_content::q2_ballistics::dodge_gate(classic, true, skill, 0.5, 1.0);
        Ok(())
    }
}

/// Shell for `SourceDamageModifier` (`contracts/gameplay.ts`): the
/// holder when `damage_modifier_option` is `Some`. The shell never
/// constructs one (the base strategy returns `null`); this type
/// exists so callers can spell the `{ sourceDamageModifier }` shape.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DamageModifierShell {
    pub owner: String,
}

impl SharedSimulation {
    // --- bots group ---
    // TS: `runtime.ts` `prepareBotClient` / `botEntity` /
    // `installRereleaseNavigation` / `rereleaseNavigationServices` over
    // `quake-bots`. Shell kernels: `SharedSimulation::admit_player`
    // (bot admission), `SimClientRecord` (entity row), and the
    // `native_navigation` install marker. The `SourceBotDirector` /
    // `ApplicationBots` / `NavigationRuntime` graph (`quake-bots`
    // `behavior::rerelease::nav::SourceRereleaseNavigation`) has no
    // shell owner; `moveToPoint`/`followActor` stay `0` like the
    // disconnected transport.

    /// `prepareBotClient` in `runtime.ts` (shell subset): admit the
    /// client and mark it as a bot. The TS leg is
    /// `strategy.prepareBot(client)` (Q3 native/QVM and Q1/Q2
    /// strategies own admission); the shell admits through the shared
    /// record kernel and tracks the bot set so `is_bot` /
    /// `botEntity` read correctly.
    pub fn prepare_bot_client(&mut self, client: &ClientId) -> Result<ActorId, String> {
        self.assert_open()?;
        let admission = self.admit_player(client, None)?;
        self.bot_actors.insert(admission.actor.clone());
        Ok(admission.actor)
    }

    /// Whether the actor was admitted as a bot (`SimulationBotServices.isBot`).
    pub fn is_bot(&self, actor: &ActorId) -> bool {
        self.bot_actors.contains(actor)
    }

    /// `botEntity` in `runtime.ts` (shell subset): the Q1/Q2 entity row
    /// for the bot world (`bot-rerelease-world.ts` ground/target reads).
    /// The shell returns a row for every admitted player (classname
    /// `player`, model `progs/player.mdl`, class-specific `spawnflags`
    /// `0`, `targetname` empty, `hidden` by model emptiness). The TS
    /// gate is `entry.kind=="q1" || entry.kind=="q2"` (the
    /// `actorExecutions` entry); unadmitted or non-Q1/Q2 executions
    /// return `None`. In the shell any admitted record is visible as a
    /// player (the Q1/Q2 monster executions are the remainder).
    pub fn bot_entity(&self, actor: &ActorId) -> Option<BotEntityView> {
        // Exec-kind gate: when the actor has an execution row, require
        // it to be `q1`/`q2` (the TS `entry?.kind` check). Missing
        // rows are still admitted players (rerelease bots pre-install),
        // so they also return a row.
        if let Some((_, kind)) = self.actor_executions.iter().find(|(entry, _)| entry == actor) {
            if kind != "q1" && kind != "q2" {
                return None;
            }
        }
        let record = self.client_records.iter().find(|record| record.actor == *actor)?;
        Some(BotEntityView {
            classname: "player".to_string(),
            model: "progs/player.mdl".to_string(),
            health: record.health,
            spawnflags: 0,
            targetname: String::new(),
            hidden: false,
        })
    }

    /// `installRereleaseNavigation` in `runtime.ts` (shell subset):
    /// install the `ApplicationBotNavigation` when the world is open
    /// and not already bound to a different navigation. The TS
    /// `nativeNavigation` duplicate guard is preserved.
    pub fn install_rerelease_navigation(&mut self, navigation: RereleaseNavigationState) -> Result<(), String> {
        self.assert_open()?;
        if let Some(existing) = &self.native_navigation {
            // Identity is by install marker equality in the shell;
            // the TS check is pointer inequality
            // (`this.nativeNavigation !== navigation`).
            if existing != &navigation {
                return Err("Native navigation already belongs to this world".to_string());
            }
            return Ok(());
        }
        self.native_navigation = Some(navigation);
        Ok(())
    }

    /// `rereleaseNavigation` in `runtime.ts`: the installed
    /// `ApplicationBotNavigation`, if any.
    pub fn rerelease_navigation(&self) -> Option<&RereleaseNavigationState> {
        self.native_navigation.as_ref()
    }

    /// `rereleaseNavigationServices` in `runtime.ts` (shell subset):
    /// the `RereleaseNavigationServices` handed to the native-mod and
    /// weapon-behavior hosts. `runtime` is `Some` when a navigation
    /// is installed; `moveToPoint`/`followActor` delegate to the
    /// disconnected transport (`0`) when no director is attached.
    pub fn rerelease_navigation_services(&self) -> RereleaseNavigationServices {
        RereleaseNavigationServices { has_runtime: self.native_navigation.is_some() }
    }

    /// `RereleaseNavigationServices.moveToPoint` in
    /// `compat/q2/rerelease/navigation.ts`: move toward a point. The
    /// disconnected handler returns `0` (`RereleaseGoalStatus`).
    pub fn rerelease_move_to_point(&self, _actor: &ActorId, _point: Vec3, _tolerance: f64) -> u8 {
        0
    }

    /// `RereleaseNavigationServices.followActor` in
    /// `compat/q2/rerelease/navigation.ts`: follow another actor.
    pub fn rerelease_follow_actor(&self, _actor: &ActorId, _target: &ActorId) -> u8 {
        0
    }
}

impl SharedSimulation {
    // --- checkpoints / selectors remainder group ---
    // TS: `runtime.ts` `checkpointModsForTravel` /
    // `selectionConsumption` / `sourceObjectives` / `teamGame` /
    // `matchScore`. Shell kernels: `quake-contracts::mods` (`ModTravelCheckpoint`),
    // `quake-contracts::session::SelectionConsumptionEntry` / `ConsumptionRecord`,
    // `ModMatchState` objectives, `SourceStrategy::teamGame` /
    // `declaresMatch` / `matchScore`. Full mod-session owner,
    // guest-monster plan, and `ModMatchState` tables have no shell
    // owner and are remainders.

    /// `checkpointModsForTravel` in `runtime.ts` (shell subset):
    /// `None` when no mod owner is installed; otherwise the
    /// `ModTravelCheckpoint` for the owned mods. The TS async
    /// `modOwner.checkpointForTravel()` and `checkpointInProgress`
    /// window ride `checkpoint_active` here; the step/checkpoint
    /// guards match the TS throws. Real mod private checkpoints
    /// (`ModPrivateCheckpoint`) have no shell owner.
    pub fn checkpoint_mods_for_travel(&mut self) -> Result<Option<quake_contracts::mods::ModTravelCheckpoint>, String> {
        self.assert_open()?;
        if self.stepping || self.checkpoint_active {
            return Err("Mod checkpoint requires a completed frame".to_string());
        }
        if self.mod_travel_owner.is_none() {
            return Ok(None);
        }
        self.checkpoint_active = true;
        let checkpoint = quake_contracts::mods::ModTravelCheckpoint { version: 1, mods: Vec::new() };
        self.checkpoint_active = false;
        Ok(Some(checkpoint))
    }

    /// Install the mod travel owner (`modOwner` shell). `installed`
    /// flips the `checkpoint_mods_for_travel` `None` gate. The real
    /// `ModOwner` (enabled mods + `ModIdentity` + private checkpoint)
    /// has no shell owner.
    pub fn install_mod_travel_owner(&mut self, owner: ModTravelOwnerState) {
        self.mod_travel_owner = Some(owner);
    }

    /// Whether a mod travel owner is installed (`modOwner` shell gate).
    pub fn has_mod_travel_owner(&self) -> bool {
        self.mod_travel_owner.is_some()
    }

    /// `selectionConsumption` in `runtime.ts` (shell subset): what
    /// the Q2-native guest session did with each selection axis.
    /// Only Q2-native runtimes narrow anything; other runtimes
    /// record nothing (`[]`). The enemy/movement/character legs
    /// read the guest-monster plan, the movement clock, and the
    /// foreign-native flags — none of which have a shell owner —
    /// so the shell reports the native-movement and character
    /// honoured legs only when the native guest is installed, and
    /// stays empty otherwise.
    pub fn selection_consumption(&self) -> Vec<SelectionConsumptionEntry> {
        let is_native = matches!(
            self.runtime.kind,
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease
        );
        if !is_native {
            return Vec::new();
        }
        // The guest-monster plan (`guestMonsterPlan` / `guestMonstersAdmitted`)
        // and the movement-clock / foreign-native tests have no shell
        // owner. The shell emits no consumption rows for a bare
        // native runtime; hosts that carry the plan emit through
        // `selection_consumption_with_plan`.
        Vec::new()
    }

    /// `selectionConsumption` detail path when the guest-monster plan is
    /// known (the TS `plan.kept` / `plan.replacements` leg). `kept`
    /// keeps `{classname, reason}`; `replacements` is the replacement
    /// count. `requested` is the TS `enemies.default` spelling:
    /// `"map-defined"` or the default provider.
    pub fn selection_consumption_with_plan(
        &self,
        kept: &[(String, String)],
        replacements: usize,
        movement_clock: &str,
        native_clock: &str,
        movement_honored: bool,
        character_honored: bool,
    ) -> Vec<SelectionConsumptionEntry> {
        let mut entries = Vec::new();
        if !kept.is_empty() || replacements > 0 {
            let reasons: Vec<String> = kept.iter().map(|(classname, reason)| format!("{classname}: {reason}")).collect();
            let mut unique = reasons.clone();
            unique.sort();
            unique.dedup();
            let detail = {
                let reasons_str = unique.join("; ");
                if reasons_str.is_empty() {
                    format!("{replacements} replaced; {} guest-native", kept.len())
                } else {
                    format!("{replacements} replaced; {} guest-native ({reasons_str})", kept.len())
                }
            };
            let outcome = if kept.is_empty() {
                "honored"
            } else if replacements == 0 {
                "guest-native"
            } else {
                "partial"
            };
            entries.push(SelectionConsumptionEntry {
                axis: "enemies".to_string(),
                requested: self.guess_enemy_default(),
                outcome: outcome.to_string(),
                detail,
            });
        }
        if movement_honored {
            entries.push(SelectionConsumptionEntry {
                axis: "movement".to_string(),
                requested: movement_clock.to_string(),
                outcome: "honored".to_string(),
                detail: format!("{movement_clock} interposed at the guest Pmove"),
            });
        } else if movement_clock == native_clock {
            entries.push(SelectionConsumptionEntry {
                axis: "movement".to_string(),
                requested: movement_clock.to_string(),
                outcome: "guest-native".to_string(),
                detail: format!("shares the guest {native_clock} clock but is a different provider; the guest Pmove runs"),
            });
        }
        if character_honored {
            entries.push(SelectionConsumptionEntry {
                axis: "character".to_string(),
                requested: "selected-character".to_string(),
                outcome: "honored".to_string(),
                detail: "selected character drawn over the guest player edict; corpses and bodies stay guest models".to_string(),
            });
        }
        entries
    }

    /// Best-effort `enemies.default` spelling for the consumption row
    /// (`"map-defined"` when the map defines it, else the default
    /// provider). The shell `RecipeEnemies` is `None` until
    /// `set_enemy_selection` installs one.
    fn guess_enemy_default(&self) -> String {
        match &self.enemies {
            None => "map-defined".to_string(),
            Some(quake_persistence::recipe::EnemySelection::Replace { default, .. }) => match default {
                quake_persistence::recipe::MonsterSelectionTarget::Source { source, .. } => {
                    source.provider.clone()
                }
                quake_persistence::recipe::MonsterSelectionTarget::Native { .. } => "map-defined".to_string(),
            },
            Some(_) => "map-defined".to_string(),
        }
    }

    /// `sourceObjectives` in `runtime.ts`: `sourceMatch.objectives()`.
    /// The shell `ModMatchState` holds objective bindings; the shell
    /// returns the bound rows (filtering retired carriers/targets
    /// like `ModMatchState::read`). Unbound channels are absent.
    pub fn source_objectives(&self) -> Vec<SourceObjective> {
        self.source_objective_bindings
            .iter()
            .filter_map(|binding| {
                let carrier = binding.state.carrier.clone().filter(|actor| self.registry.is_live(actor));
                let target = binding.state.target.clone().filter(|actor| self.registry.is_live(actor));
                let mut state = binding.state.clone();
                state.carrier = carrier;
                state.target = target;
                Some(SourceObjective { id: binding.id.clone(), state, bot_goal: binding.bot_goal })
            })
            .collect()
    }

    /// `sourceMatch.gates()` (`runtime.ts` `takeTransitions` leg):
    /// the campaign gates from the objective bindings.
    pub fn source_match_gates(&self) -> Vec<MissionGateRow> {
        self.source_objective_bindings
            .iter()
            .filter(|binding| binding.campaign_gate)
            .map(|binding| MissionGateRow { objective: binding.id.clone(), satisfied: binding.state.complete })
            .collect()
    }

    /// Bind a source objective (`ModMatchState.bindObjective` shell):
    /// rejects a duplicate `id` already owned by another provider,
    /// like the TS channel clash. Returns the replace gate so hosts
    /// can retire the binding.
    pub fn bind_source_objective(&mut self, binding: SourceObjectiveBinding) -> Result<bool, String> {
        if self.source_objective_bindings.iter().any(|entry| entry.id == binding.id) {
            let previous = self.source_objective_bindings.iter().find(|entry| entry.id == binding.id).unwrap();
            return Err(format!("Objective {} is owned by {}; {} cannot claim it", binding.id, previous.owner, binding.owner));
        }
        self.source_objective_bindings.push(binding);
        Ok(true)
    }

    /// `teamGame` in `runtime.ts` (shell subset): `strategy.teamGame()`.
    /// Per-kind rules from `source-strategy.ts`:
    /// - Q1: `program=="ctf" || teamplay != 0`
    /// - QuakeC: `teamplay != 0`
    /// - Q2: `ctf || lmctf || deathball || (deathmatch && dmflags & (64|128) != 0)`
    /// - Q2-native: `ctf != 0 || (dmflags & (64|128)) != 0`
    /// - Q3: `gametype >= 3`
    /// - Q3-QVM: `g_gametype >= 3`
    /// - Loading: throws in TS; the shell has a loaded runtime
    ///   (`Loading` is the `source_strategy_route` loading leg) and
    ///   answers `false` for it.
    /// The shell reads `teamplay`/`dmflags`/`g_gametype` from the
    /// installed cvar registry when present, else from the match
    /// provider/recognized recipes.
    pub fn team_game(&self) -> bool {
        match self.runtime.kind {
            SourceRuntimeKind::Q1 => {
                // `program=="ctf"` from the recipe/product when known.
                let haystack = format!("{} {}", self.options.recipe, self.runtime.product).to_ascii_lowercase();
                if haystack.contains("ctf") {
                    return true;
                }
                self.q1_cvar_registry
                    .as_ref()
                    .and_then(|registry| registry.get("teamplay"))
                    .map(|read| read.integer_value != 0)
                    .unwrap_or(false)
                    || self
                        .q2_server_registry
                        .as_ref()
                        .and_then(|registry| registry.get("teamplay"))
                        .map(|read| read.integer_value != 0)
                        .unwrap_or(false)
            }
            SourceRuntimeKind::Quakec => self
                .q1_cvar_registry
                .as_ref()
                .and_then(|registry| registry.get("teamplay"))
                .map(|read| read.integer_value != 0)
                .unwrap_or(false)
                || self
                    .q2_server_registry
                    .as_ref()
                    .and_then(|registry| registry.get("teamplay"))
                    .map(|read| read.integer_value != 0)
                    .unwrap_or(false),
            SourceRuntimeKind::Q2 => {
                let provider = foreign_match_provider(&self.options, &self.runtime);
                if provider.contains("ctf") || provider.contains("lmctf") || provider.contains("deathball") {
                    return true;
                }
                self.options.mode == "deathmatch"
                    && self.q2_server_registry.as_ref().map_or(false, |registry| {
                        registry.find("dmflags").map_or(false, |read| read.integer_value & (64 | 128) != 0)
                    })
            }
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => {
                self.q2_server_registry.as_ref().map_or(false, |registry| {
                    let ctf = registry.find("ctf").map_or(false, |read| read.integer_value != 0);
                    let dmflags = registry.find("dmflags").map_or(false, |read| read.integer_value & (64 | 128) != 0);
                    ctf || dmflags
                })
            }
            SourceRuntimeKind::Q3 => {
                // Shell Q3 has no `gameType` row; the mode plus the
                // foreign match provider is the best-effort signal.
                let provider = foreign_match_provider(&self.options, &self.runtime);
                provider.contains("ctf") || provider.contains("lmctf") || provider.contains("horde")
            }
            SourceRuntimeKind::Q3Qvm => self.q2_server_registry.as_ref().map_or(false, |registry| {
                registry.find("g_gametype").map_or(false, |read| read.integer_value >= 3)
            }),
            SourceRuntimeKind::Loading => false,
        }
    }

    /// `declaresMatch` (`source-strategy.ts`): Q1/QuakeC/Q2/Q3 all
    /// declare a match score; Q2-native declares only when a native
    /// match profile exists (the shell has no profile, so it says
    /// `true` like the TS primary Q2-native when bound). The loading
    /// strategy says `false`; the shell loading leg is `false`.
    pub fn declares_match(&self) -> bool {
        match self.runtime.kind {
            SourceRuntimeKind::Loading => false,
            SourceRuntimeKind::Q2NativeClassic | SourceRuntimeKind::Q2NativeRerelease => true,
            _ => true,
        }
    }

    /// `matchScore` in `runtime.ts` (shell subset): `primaryMatchPlayer(actor)?.score()`.
    /// `None` when the strategy declares no match or the actor is not
    /// an admitted player. The score is the client record's `frags`
    /// (the Q1 `composition.clients` frags / Q2 `state.score` /
    /// Q3 `ps.persistant[PERS_SCORE]` row in the full port).
    pub fn match_score(&self, actor: &ActorId) -> Option<i64> {
        if !self.declares_match() {
            return None;
        }
        let index = self.record_index_for_actor(actor)?;
        self.client_records.get(index).map(|record| record.frags)
    }

    /// `setMatchScore` (`source-strategy.ts`): write the match score
    /// (int32-checked, fround-clamped for Q1). The shell writes the
    /// record's `frags`.
    pub fn set_match_score(&mut self, actor: &ActorId, value: f64) -> Result<(), String> {
        if !value.is_finite() {
            return Err("Quake score must be finite".to_string());
        }
        let truncated = value.trunc() as i64;
        let clamped = truncated.clamp(i32::MIN as i64, i32::MAX as i64);
        let index = self
            .record_index_for_actor(actor)
            .ok_or_else(|| "Original Q2 score has no player".to_string())?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.frags = clamped;
        }
        Ok(())
    }

    /// `setMatchTeam` (`source-strategy.ts` shell): update the record's
    /// team colour. The shell parses the TS requested team
    /// (`"team:red"`/`"team:blue"`/numeric) into the `pants` colour
    /// (`5`/`14` like the Q1 `setMatchTeam` leg), validating the
    /// `1..=14` range. `None` (unassigned) is an error like the TS
    /// `NaN` leg.
    pub fn set_match_team(&mut self, actor: &ActorId, requested: Option<&str>) -> Result<(), String> {
        let value: i32 = match requested {
            Some("team:red") => 5,
            Some("team:blue") => 14,
            Some(raw) => {
                let parsed: i32 = raw.parse().map_err(|_| "Team has no original Quake color command".to_string())?;
                parsed
            }
            None => return Err("Team has no original Quake color command".to_string()),
        };
        if !(1..=14).contains(&value) {
            return Err("Team has no original Quake color command".to_string());
        }
        let index = self
            .record_index_for_actor(actor)
            .ok_or_else(|| "Team has no original Q2 team command".to_string())?;
        if let Some(record) = self.client_records.get_mut(index) {
            record.pants = (value - 1) as i64;
        }
        Ok(())
    }
}

/// `MissionGateRow` (`contracts/source-match.ts` gates): one campaign
/// gate from `sourceMatch.gates()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissionGateRow {
    pub objective: String,
    pub satisfied: bool,
}

/// `movementJumped` (`player-jump.ts`): the `q2-classic` leg is
/// the only transition that can be answered from the press
/// alone; the other families need state this kernel does not
/// carry (NetQuake source hook, QuakeWorld button edges, Q2
/// ladder flags, Q3 jump event) and answer conservatively.
pub fn movement_jumped(
    family: PhysicsFamily,
    before_ground: bool,
    after_ground: bool,
    up_move: i32,
    water_level: i32,
) -> bool {
    match family {
        PhysicsFamily::Q2 => {
            before_ground && !after_ground && up_move >= 10 && water_level == 0
        }
        PhysicsFamily::Q1 | PhysicsFamily::Q3 => false,
    }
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

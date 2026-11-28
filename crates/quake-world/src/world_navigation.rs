// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot navigation profiles and mover-admission kernels.
//! Port of the pure remainder plus the host/preload/checkpoint call-site
//! kernels of `src/app/bootstrap/simulation/navigation.ts`
//! (`botNavigationProfile`, the prediction-driver input scaling, and the
//! checkpoint remap rules) together with `createApplicationBotNavigation`:
//! recipe/map-identity assembly, guest projection-cache policy, client
//! runtime reuse, restart selection, entity/hazard/train decision rules,
//! the `ApplicationBotNavigationCheckpoint` shape with its `SaveReader`
//! restore plan, and the `predictClientMovement` probe routing. The
//! host-bound parts — `SharedSimulation`, scene queries, entity/hazard
//! lookup, map asset loading, and the AAS `NavigationRuntime` — stay
//! cross-crate behind injected closures (`ApplicationBotNavigationHost`,
//! `NavigationLoadHost`, `NavigationProfileHost`,
//! `NavigationClientCacheHost`, `NavigationPredictionHost`). Already-ported neighbours this
//! file builds on without duplicating: `quake-bots` `load_navigation`
//! and `source_mover_bounds_match`, `quake-app`
//! `predictApplicationBotMovement` and `applicationTrainConnections`,
//! and `quake-movement` locomotion capture/match/template.

use quake_contracts::math::{Bounds, Vec3};
use quake_persistence::save_value::SaveReader;
use serde_json::Value;

/// Travel modes admitted by a bot navigation profile (`TravelMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TravelMode {
    Walk,
    Crouch,
    Jump,
    Drop,
    Swim,
    WaterJump,
    Ladder,
    Mover,
    Teleport,
    JumpPad,
}

impl TravelMode {
    pub fn name(&self) -> &'static str {
        match self {
            TravelMode::Walk => "walk",
            TravelMode::Crouch => "crouch",
            TravelMode::Jump => "jump",
            TravelMode::Drop => "drop",
            TravelMode::Swim => "swim",
            TravelMode::WaterJump => "water-jump",
            TravelMode::Ladder => "ladder",
            TravelMode::Mover => "mover",
            TravelMode::Teleport => "teleport",
            TravelMode::JumpPad => "jump-pad",
        }
    }
}

/// Movement family a profile is built for (from `MovementProfile` kinds).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MovementKind {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

impl MovementKind {
    pub fn from_kind(kind: &str) -> Option<Self> {
        match kind {
            "q1-netquake" => Some(Self::Q1Netquake),
            "q1-quakeworld" => Some(Self::Q1Quakeworld),
            "q2-classic" => Some(Self::Q2Classic),
            "q2-rerelease" => Some(Self::Q2Rerelease),
            "q3" => Some(Self::Q3),
            _ => None,
        }
    }
}

/// `NavigationProfile` from `bots/navigation` as consumed by
/// `botNavigationProfile` in `simulation/navigation.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationProfile {
    pub movement_kind: MovementKind,
    pub crouches: bool,
    pub has_crouched_shape: bool,
    pub capabilities: Vec<TravelMode>,
    pub maximum_step: f64,
    pub minimum_floor_normal: f64,
    pub maximum_drop: f64,
    pub team: Option<i64>,
    pub monster: bool,
}

/// `botNavigationProfile`: walking modes always; crouching adds `crouch`;
/// Q3 adds teleport/jump-pad (TFL_DEFAULT includes both, routing selects
/// by travel flag).
pub fn bot_navigation_profile(movement_kind: MovementKind) -> NavigationProfile {
    let crouches = matches!(
        movement_kind,
        MovementKind::Q2Classic | MovementKind::Q2Rerelease | MovementKind::Q3
    );
    let mut capabilities = vec![
        TravelMode::Walk,
        TravelMode::Jump,
        TravelMode::Drop,
        TravelMode::Swim,
        TravelMode::WaterJump,
        TravelMode::Ladder,
        TravelMode::Mover,
    ];
    if crouches {
        capabilities.insert(1, TravelMode::Crouch);
    }
    if movement_kind == MovementKind::Q3 {
        capabilities.push(TravelMode::Teleport);
        capabilities.push(TravelMode::JumpPad);
    }
    NavigationProfile {
        movement_kind,
        crouches,
        has_crouched_shape: crouches,
        capabilities,
        maximum_step: 18.0,
        minimum_floor_normal: 0.7,
        maximum_drop: 128.0,
        team: None,
        monster: false,
    }
}

/// Prediction-driver input for one navigation action: planar motion scaled
/// to `min(400, dist * 20) / dist`, vertical full-thrust for jump-like
/// modes and full-down for crouch.
pub fn navigation_input_delta(from: Vec3, to: Vec3, mode: TravelMode) -> Vec3 {
    let x = to.x - from.x;
    let y = to.y - from.y;
    let distance = ((x as f64).hypot(y as f64)) as f32;
    let scale = if distance == 0.0 {
        0.0
    } else {
        ((distance * 20.0).min(400.0)) / distance
    };
    let vertical = match mode {
        TravelMode::Jump | TravelMode::WaterJump | TravelMode::Ladder => 400.0,
        TravelMode::Crouch => -400.0,
        _ => 0.0,
    };
    Vec3 {
        x: x * scale,
        y: y * scale,
        z: vertical,
    }
}

/// Prediction-driver origin for one navigation action: the previous
/// active state's origin, or the request origin when no previous
/// prediction is active (the TS `at` selection around
/// `movementOrigin(previous.state)`; the host resolves
/// `movementOrigin` through `quake-app`'s helper).
pub fn driver_input_origin(previous_origin: Option<Vec3>, request_from: Vec3) -> Vec3 {
    previous_origin.unwrap_or(request_from)
}

/// Navigation world `revision` (`simulation.timeSeconds * 1000`).
pub fn world_revision(time_seconds: f64) -> f64 {
    time_seconds * 1000.0
}

/// Navigation world `passActor` (`selectedPlayer?.actor.id ?? null`).
pub fn world_pass_actor(selected_actor: Option<i64>) -> Option<i64> {
    selected_actor
}

/// `createApplicationBotNavigation` recipe guard: the navigation and
/// simulation volumes must share one loaded recipe.
pub fn check_recipe_match(content_recipe: &str, simulation_recipe: &str) -> Result<(), String> {
    if content_recipe == simulation_recipe {
        Ok(())
    } else {
        Err("Navigation and simulation must use the same loaded recipe".to_string())
    }
}

/// `playerFor` not-admitted error.
pub fn player_not_admitted_error(client: i64) -> String {
    format!("Navigation client {client} is not admitted")
}

/// `playerFor`: resolve an admitted client slot, else the
/// not-admitted error.
pub fn require_admitted_client(players: &[i64], client: i64) -> Result<i64, String> {
    players
        .iter()
        .copied()
        .find(|slot| *slot == client)
        .ok_or_else(|| player_not_admitted_error(client))
}

/// `players()[0] ?? null` with the locomotion-template fallback used
/// for the initial profile and for `restartRound` when no player
/// exists.
pub fn first_player_or_template(first: Option<i64>, template: i64) -> i64 {
    first.unwrap_or(template)
}

/// `worldFor` prediction driver selection: the bound player when
/// present, otherwise the first admission.
pub fn driver_selected_player(selected: Option<i64>, first: Option<i64>) -> Option<i64> {
    selected.or(first)
}

/// Host-injected entity binding query (the TS `entity` closure over the
/// simulation scene). Returns whether the mover is `enabled` and whether
/// it is `locked`; `None` means the binding does not resolve to a mover.
pub trait NavigationEntityHost {
    fn mover_state(&self, binding_index: u32) -> Option<NavigationMoverState>;
}

/// `NavigationEntity` mover state for one binding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationMoverState {
    pub enabled: bool,
    pub locked: bool,
}

/// Host-injected hazard query (the TS `hazard` closure).
pub trait NavigationHazardHost {
    /// True when any trigger-hurt touches the bounds.
    fn is_hazardous(&self, minimum: Vec3, maximum: Vec3) -> bool;
}

/// Checkpoint client-remap validation from `restoreCheckpoint`:
/// remapped clients must be non-negative integers and unique both in the
/// saved slot and in the remapped target.
pub fn validate_client_remap(pairs: &[(i64, i64)]) -> Result<(), String> {
    let mut saved_seen: Vec<i64> = Vec::new();
    let mut target_seen: Vec<i64> = Vec::new();
    for (saved, client) in pairs {
        if *client < 0 {
            return Err("invalid or duplicate navigation client mapping".to_string());
        }
        if saved_seen.contains(saved) || target_seen.contains(client) {
            return Err("invalid or duplicate navigation client mapping".to_string());
        }
        saved_seen.push(*saved);
        target_seen.push(*client);
    }
    Ok(())
}

/// Host seam for the `createApplicationBotNavigation` player
/// closures over `SharedSimulation`: guest presence, admitted slot
/// lists, the guest projection cache, simulation time, and key
/// inventory. `quake-app` implements this.
pub trait ApplicationBotNavigationHost {
    /// `simulation.q3Guest() !== null`.
    fn has_q3_guest(&self) -> bool;
    /// Admitted movement-player slots when there is no Q3 guest
    /// (`simulation.players().flatMap(movementPlayer)` branch).
    fn host_player_slots(&self) -> Vec<i64>;
    /// Live guest player slots (`guest.players()`).
    fn guest_player_slots(&self) -> Vec<i64>;
    /// Whether the guest projection cache already holds `client`.
    fn guest_projection_cached(&self, client: i64) -> bool;
    /// Admitted actor identity for an admitted slot (the
    /// `playerFor`/`worldFor` margin's shared `player.actor.id`).
    fn admitted_actor(&self, slot: i64) -> Option<i64>;
    /// `simulation.timeSeconds` (drives `world_revision`).
    fn time_seconds(&self) -> f64;
    /// Key inventory (`simulation.inventory.count(actor, key)`).
    fn inventory_count(&self, actor: i64, key: &str) -> i64;
    /// Guest projection fill on a cache miss
    /// (`guestMovementProjection(guest, player, content.recipe)`).
    fn project_guest(&mut self, client: i64);
}

/// Departed guest clients pruned from the projection cache before
/// the current admission is read: cached slots absent from `current`.
pub fn guest_cache_evictions(cached: &[i64], current: &[i64]) -> Vec<i64> {
    cached
        .iter()
        .copied()
        .filter(|client| !current.contains(client))
        .collect()
}

/// Whether `client` needs a fresh `guestMovementProjection`.
pub fn guest_projection_missing(cached: &[i64], client: i64) -> bool {
    !cached.contains(&client)
}

/// `NavigationMapIdentity` as assembled by
/// `createApplicationBotNavigation` (`name` from the recipe geometry
/// request path, `format` from the decoded world kind, `digest` from
/// the recipe geometry). Identity validation itself (`Navigation map
/// identity and decoded geometry disagree`, candidate probing,
/// provenance) lives in `quake-bots` `load_navigation`; this type is
/// the call-site value it receives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NavigationMapIdentity {
    pub name: String,
    pub format: String,
    pub digest: String,
}

/// Assemble the load-time map identity.
pub fn navigation_map_identity(
    requested_path: &str,
    format: &str,
    digest: &str,
) -> NavigationMapIdentity {
    NavigationMapIdentity {
        name: requested_path.to_string(),
        format: format.to_string(),
        digest: digest.to_string(),
    }
}

/// Host seam for the `loadNavigation` preload call (with
/// `applicationTrainConnections`): `quake-app` implements this by
/// calling `quake-bots` `load_navigation` over the shared scene
/// world. Returns the host's opaque loaded-runtime handle.
pub trait NavigationLoadHost {
    fn load_navigation(
        &self,
        map: &NavigationMapIdentity,
        map_bytes: &[u8],
        navigation_content: Option<&str>,
    ) -> Result<usize, String>;
}

/// `forClient` reuse gate: same player identity and a locomotion
/// match (`cached.player === player && playerLocomotionMatches`).
pub fn reuse_client_runtime(same_player: bool, locomotion_matches: bool) -> bool {
    same_player && locomotion_matches
}

/// `checkpoint` `reusable` flag: the current admission is still the
/// cached player with a matching locomotion.
pub fn checkpoint_reusable(current_is_cached_player: bool, locomotion_matches: bool) -> bool {
    current_is_cached_player && locomotion_matches
}

/// `ApplicationBotNavigationCheckpoint` version.
pub const APPLICATION_NAVIGATION_CHECKPOINT_VERSION: i64 = 1;

/// `restoreCheckpoint` reader path
/// (`new SaveReader(value, "applicationNavigation")`).
pub const APPLICATION_NAVIGATION_CHECKPOINT_PATH: &str = "applicationNavigation";

/// Remap validation failure
/// (`entry.fail("invalid or duplicate navigation client mapping")`).
pub const NAVIGATION_REMAP_ERROR: &str = "invalid or duplicate navigation client mapping";

/// One `clients` entry of `ApplicationBotNavigationCheckpoint`: the
/// runtime checkpoint rides as an opaque JSON value (the TS
/// `NavigationRuntimeCheckpoint` object).
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationCheckpointClient {
    pub client: i64,
    pub reusable: bool,
    pub runtime: Value,
}

/// `ApplicationBotNavigationCheckpoint`.
#[derive(Clone, Debug, PartialEq)]
pub struct ApplicationBotNavigationCheckpoint {
    pub version: i64,
    pub base: Value,
    pub clients: Vec<NavigationCheckpointClient>,
}

impl ApplicationBotNavigationCheckpoint {
    /// `checkpoint()`: version 1, base checkpoint, ordered entries.
    pub fn new(base: Value, clients: Vec<NavigationCheckpointClient>) -> Self {
        Self {
            version: APPLICATION_NAVIGATION_CHECKPOINT_VERSION,
            base,
            clients,
        }
    }
}

/// One saved `clients` entry decoded by `plan_checkpoint_restore`.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckpointClientInput {
    pub saved: i64,
    pub reusable: bool,
    pub runtime: Value,
}

/// One restore-ready client: saved slot, remapped client, the
/// reusable flag, and the runtime payload to restore.
#[derive(Clone, Debug, PartialEq)]
pub struct RestoredNavigationClient {
    pub saved: i64,
    pub client: i64,
    pub reusable: bool,
    pub runtime: Value,
}

/// Decoded `restoreCheckpoint` plan: the base payload plus the
/// validated client list. The host restores base into a temporary
/// runtime first, then copies it into the live base, and replaces
/// the client cache with the restored entries.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckpointRestorePlan {
    pub base: Value,
    pub clients: Vec<RestoredNavigationClient>,
}

/// Restored `playerFor` slot: reusable entries re-admit their client;
/// non-reusable entries restore against the template locomotion.
pub fn restored_player_slot(reusable: bool, client: i64) -> Option<i64> {
    if reusable {
        Some(client)
    } else {
        None
    }
}

/// `restoreCheckpoint` decoding and remap validation: SaveReader
/// over the `applicationNavigation` path, version literal 1, base
/// payload, per-client `integer(0)`/`boolean` decode, and the
/// safe-integer non-negative unique-slot remap checks.
pub fn plan_checkpoint_restore(
    value: &Value,
    remap_client: &dyn Fn(i64) -> i64,
) -> Result<CheckpointRestorePlan, String> {
    let reader = SaveReader::with_path(value, APPLICATION_NAVIGATION_CHECKPOINT_PATH);
    reader
        .field("version")
        .and_then(|field| field.literal_i64(APPLICATION_NAVIGATION_CHECKPOINT_VERSION))
        .map_err(|error| error.to_string())?;
    let base_reader = reader.field("base").map_err(|error| error.to_string())?;
    let base = match base_reader.raw() {
        Some(base) => base.clone(),
        None => {
            return Err(base_reader
                .fail::<Value>("expected a value")
                .unwrap_err()
                .to_string())
        }
    };
    let inputs = reader
        .field("clients")
        .map_err(|error| error.to_string())?
        .list(|entry| {
            let saved = entry.field("client")?.integer(0)?;
            let reusable = entry.field("reusable")?.boolean()?;
            let runtime_reader = entry.field("runtime")?;
            let runtime = match runtime_reader.raw() {
                Some(runtime) => runtime.clone(),
                None => return runtime_reader.fail::<CheckpointClientInput>("expected a value"),
            };
            Ok(CheckpointClientInput {
                saved,
                reusable,
                runtime,
            })
        })
        .map_err(|error| error.to_string())?;
    let mut saved_seen: Vec<i64> = Vec::new();
    let mut client_seen: Vec<i64> = Vec::new();
    let mut restored = Vec::new();
    for input in &inputs {
        let client = remap_client(input.saved);
        if !(0..=9_007_199_254_740_991).contains(&client)
            || saved_seen.contains(&input.saved)
            || client_seen.contains(&client)
        {
            return Err(NAVIGATION_REMAP_ERROR.to_string());
        }
        saved_seen.push(input.saved);
        client_seen.push(client);
        restored.push(RestoredNavigationClient {
            saved: input.saved,
            client,
            reusable: input.reusable,
            runtime: input.runtime.clone(),
        });
    }
    Ok(CheckpointRestorePlan {
        base,
        clients: restored,
    })
}

/// Host seam for the restore apply step: `quake-app` restores the
/// base into a temporary runtime and copies it into the live base,
/// admits reusable clients (`playerFor`, whose not-admitted error
/// surfaces before any runtime restore), and replaces the client
/// cache with the restored entries.
pub trait NavigationCheckpointHost {
    fn restore_base_runtime(&mut self, base: &Value) -> Result<(), String>;
    fn restore_client_runtime(
        &mut self,
        client: i64,
        reusable: bool,
        runtime: &Value,
    ) -> Result<(), String>;
    fn admit_client(&self, client: i64) -> Result<(), String>;
}

/// Slot-selection outcome of the `entity` binding scan: the TS
/// closure returns the mover only when exactly one linked model
/// matches the authored bounds (`if (model !== null) return null`
/// — a second match, even on the same model, is ambiguous). Each
/// candidate's match uses `quake-bots`
/// `source_mover_bounds_match` over
/// `[body.state.origin, entity.pos1, entity.pos2]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoundModelSelection {
    Unresolved,
    Selected(i32),
    Ambiguous,
}

/// Resolve the bound model from the matched model numbers in scan
/// order.
pub fn select_bound_model(matched_models: &[i32]) -> BoundModelSelection {
    match matched_models.len() {
        0 => BoundModelSelection::Unresolved,
        1 => BoundModelSelection::Selected(matched_models[0]),
        _ => BoundModelSelection::Ambiguous,
    }
}

/// Q1 door key from master spawnflags (`spawnflags & 8` gold, else
/// `& 16` silver, else none).
pub fn q1_door_key(spawnflags: i64) -> Option<&'static str> {
    if spawnflags & 8 != 0 {
        Some("q1:key/gold")
    } else if spawnflags & 16 != 0 {
        Some("q1:key/silver")
    } else {
        None
    }
}

/// Q1 key need: a keyed master with a touch function whose actor is
/// absent or holds zero of the key.
pub fn q1_needs_key(
    key_present: bool,
    touch_present: bool,
    has_player: bool,
    inventory_count: i64,
) -> bool {
    key_present && touch_present && (!has_player || inventory_count == 0)
}

/// Q1 mover enabled (`q1.solid === "bsp"`).
pub fn q1_mover_enabled(solid_is_bsp: bool) -> bool {
    solid_is_bsp
}

/// Q1 mover locked for the `func_plat`/`func_door` branches.
pub fn q1_mover_locked(
    classname: &str,
    activated: bool,
    state: &str,
    targetname: &str,
    max_health: i64,
    spawnflags: i64,
    needs_key: bool,
) -> bool {
    if classname == "func_plat" {
        !activated
    } else {
        classname == "func_door"
            && (state == "bottom" || state == "down")
            && (!targetname.is_empty() || max_health > 0 || spawnflags & 4 != 0 || needs_key)
    }
}

/// Q2 mover enabled (`entity.solid === "brush"`).
pub fn q2_mover_enabled(solid_is_brush: bool) -> bool {
    solid_is_brush
}

/// Q3 `MoverState` (`POS1..=TWO_TO_ONE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3MoverState {
    Pos1,
    Pos2,
    OneToTwo,
    TwoToOne,
}

impl Q3MoverState {
    /// Numeric `MoverState` → enum (`None` for unknown values).
    pub fn from_value(value: i64) -> Option<Self> {
        match value {
            0 => Some(Self::Pos1),
            1 => Some(Self::Pos2),
            2 => Some(Self::OneToTwo),
            3 => Some(Self::TwoToOne),
            _ => None,
        }
    }
}

/// Q3 mover enabled (`native.r.linked`).
pub fn q3_mover_enabled(linked: bool) -> bool {
    linked
}

/// Q3 mover locked at `POS1` for automatic doors or targeted plats.
pub fn q3_mover_locked(
    mover_state: Q3MoverState,
    classname: &str,
    automatic: bool,
    targetname_present: bool,
) -> bool {
    mover_state == Q3MoverState::Pos1
        && ((classname == "func_door" && !automatic)
            || (classname == "func_plat" && targetname_present))
}

/// Q3 mover destination by motion direction.
pub fn q3_mover_destination(mover_state: Q3MoverState, pos1: Vec3, pos2: Vec3) -> Option<Vec3> {
    match mover_state {
        Q3MoverState::OneToTwo => Some(pos2),
        Q3MoverState::TwoToOne => Some(pos1),
        _ => None,
    }
}

/// Elevator phase (`NavigationEntityState.elevator.phase`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ElevatorPhase {
    Bottom,
    Up,
    Top,
    Down,
}

impl ElevatorPhase {
    /// Q1 mover `state` name.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "bottom" => Some(Self::Bottom),
            "up" => Some(Self::Up),
            "top" => Some(Self::Top),
            "down" => Some(Self::Down),
            _ => None,
        }
    }
}

/// `NavigationEntityState.elevator`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ElevatorState {
    pub origin: Vec3,
    pub bottom: Vec3,
    pub top: Vec3,
    pub phase: ElevatorPhase,
}

/// `NavigationEntityState.train` stop.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainStop {
    pub id: i64,
    pub origin: Vec3,
    pub next: Option<i64>,
    pub wait: f64,
    pub teleport: bool,
}

/// `NavigationEntityState.train`.
#[derive(Clone, Debug, PartialEq)]
pub struct TrainState {
    pub origin: Vec3,
    pub running: bool,
    pub stops: Vec<TrainStop>,
}

/// `NavigationEntityState` (TS `bots/navigation/types.ts`): the full
/// entity closure result. `NavigationMoverState` remains the small
/// admission view; the host fills the destination/elevator/train
/// fields through the kernels above.
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationEntityState {
    pub actor: i64,
    pub enabled: bool,
    pub locked: bool,
    pub bounds: Bounds,
    pub velocity: Vec3,
    pub destination: Option<Vec3>,
    pub elevator: Option<ElevatorState>,
    pub train: Option<TrainState>,
}

/// Q1 `trigger_hurt` kill branch.
pub fn q1_trigger_hurt(classname: &str, solid: &str, damage: i64, touch_present: bool) -> bool {
    classname == "trigger_hurt" && solid == "trigger" && damage > 0 && touch_present
}

/// Q2 `trigger_hurt` kill branch. `timestamp_ok` is
/// `entity.timestamp <= q2.game.host.now()`.
pub fn q2_trigger_hurt(
    classname: &str,
    solid: &str,
    damage: i64,
    touch_present: bool,
    timestamp_ok: bool,
) -> bool {
    classname == "trigger_hurt" && solid == "trigger" && damage > 0 && touch_present && timestamp_ok
}

/// Q3 `trigger_hurt` kill branch. `timestamp_ok` is
/// `native.timestamp <= q3.level.time`.
pub fn q3_trigger_hurt(
    classname: &str,
    linked: bool,
    damage: i64,
    touch_present: bool,
    timestamp_ok: bool,
) -> bool {
    classname == "trigger_hurt" && linked && damage > 0 && touch_present && timestamp_ok
}

/// `sourceTravelType` stamped on `applicationTrainConnections` links.
pub const TRAIN_CONNECTION_SOURCE_TRAVEL_TYPE: i32 = 7;

/// `applicationTrainConnections` ride offset: stop origin on the
/// mover's local top-center plus the profile clearance.
pub fn train_riding_point(origin: Vec3, local: &Bounds, shape_min_z: f32) -> Vec3 {
    Vec3 {
        x: origin.x + (local.min.x + local.max.x) / 2.0,
        y: origin.y + (local.min.y + local.max.y) / 2.0,
        z: origin.z + local.max.z - shape_min_z + 0.125,
    }
}

/// `applicationTrainConnections` link cost: dwell plus 3D distance
/// over train speed.
pub fn train_connection_travel_seconds(wait: f64, from: Vec3, to: Vec3, speed: f64) -> f64 {
    let dx = from.x as f64 - to.x as f64;
    let dy = from.y as f64 - to.y as f64;
    let dz = from.z as f64 - to.z as f64;
    wait + (dx * dx + dy * dy + dz * dz).sqrt() / speed
}

/// `applicationTrainConnections` train speed: the destination's
/// non-zero speed on rerelease builds, else the train's own speed.
pub fn train_connection_speed(
    edition_is_rerelease: bool,
    destination_speed: f64,
    entity_speed: f64,
) -> f64 {
    if edition_is_rerelease && destination_speed != 0.0 {
        destination_speed
    } else {
        entity_speed
    }
}

/// `applicationTrainConnections` leg admissibility: non-negative
/// dwell, no teleports on either leg, a linked next stop, and a
/// positive speed.
pub fn train_connection_admissible(
    wait: f64,
    teleport: bool,
    has_next: bool,
    next_teleport: bool,
    speed: f64,
) -> bool {
    wait >= 0.0 && !teleport && has_next && !next_teleport && speed > 0.0
}

/// `crouchedBounds`: the profile crouched body, else the standing body.
pub fn crouched_or_standing_bounds(crouched: Option<Bounds>, standing: Bounds) -> Bounds {
    crouched.unwrap_or(standing)
}

/// `travelWeapon` (`() => null`).
pub fn travel_weapon() -> Option<i64> {
    None
}

/// `predictClientMovement` probe (entity `-1` and below: the
/// jump-pad item test with no owner physics).
pub fn is_navigation_probe(entity_num: i64) -> bool {
    entity_num < 0
}

/// `predictClientMovement` delivery shape (`projectBotMovement`):
/// end/velocity/frames/stopEvent/endArea/trajectory/seconds/
/// grounded/waterLevel/trace/bounds. `end_area`, `has_trace`, and
/// `has_bounds` carry the TS `null` branches.
#[derive(Clone, Debug, PartialEq)]
pub struct NavigationPrediction {
    pub end: Vec3,
    pub velocity: Vec3,
    pub frames: i64,
    pub stop_event: i64,
    pub end_area: Option<i64>,
    pub trajectory: Vec<Vec3>,
    pub seconds: f64,
    pub grounded: bool,
    pub water_level: i64,
    pub has_trace: bool,
    pub has_bounds: bool,
}

/// Zero probe prediction with no admitted player: origin held,
/// nothing traversed, no trace/bounds.
pub fn probe_prediction(origin: Vec3, velocity: Vec3) -> NavigationPrediction {
    NavigationPrediction {
        end: origin,
        velocity,
        frames: 0,
        stop_event: 0,
        end_area: None,
        trajectory: vec![origin],
        seconds: 0.0,
        grounded: false,
        water_level: 0,
        has_trace: false,
        has_bounds: false,
    }
}

/// `predictClientMovement` runtime routing: probes run through the
/// first admission's runtime, otherwise their own. `None` means no
/// admitted player exists for the probe.
pub fn prediction_runtime_client(entity_num: i64, first_slot: Option<i64>) -> Option<i64> {
    if is_navigation_probe(entity_num) {
        first_slot
    } else {
        Some(entity_num)
    }
}

/// `ApplicationBotNavigationOptions` (`createApplicationBotNavigation`
/// `options`): the loaded-content and simulation fields the factory
/// reads. `content_recipe` / `simulation_recipe` are the two recipe
/// identities the factory guards equal; the map fields assemble the
/// `NavigationMapIdentity` for `NavigationLoadHost`; `map_bytes`
/// and `navigation_content` ride the preload call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApplicationBotNavigationOptions {
    pub content_recipe: String,
    pub simulation_recipe: String,
    pub requested_map_path: String,
    pub map_format: String,
    pub map_digest: String,
    pub map_bytes: Vec<u8>,
    pub navigation_content: Option<String>,
}

/// Cached per-client navigation entry (`CachedNavigation` in the TS
/// factory): the admitted slot that owned the runtime and the opaque
/// runtime handle. The locomotion snapshot
/// (`capturePlayerLocomotion` / `playerLocomotionMatches`) stays
/// host-side in the `NavigationClientCacheHost` implementation, in
/// `quake-movement` terms. The TS player identity
/// (`cached.player === player`) is the admitted slot here;
/// insertion order matches the TS `Map` iteration order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CachedNavigationClient {
    pub client: i64,
    pub player_slot: i64,
    pub runtime: usize,
}

/// Profile host seam for the factory: the movement family and body
/// bounds of an admitted slot, or of the locomotion template for
/// `None` (`botNavigationProfile` / `playerCrouchedBounds` /
/// `standingBounds`). `quake-app` implements this.
pub trait NavigationProfileHost {
    /// `MovementKind` for the slot (template for `None`).
    fn movement_kind(&self, slot: Option<i64>) -> MovementKind;
    /// Standing body of the slot (template for `None`).
    fn standing_bounds(&self, slot: Option<i64>) -> Bounds;
    /// Crouched body of the slot (template for `None`), when the
    /// profile carries a crouched shape.
    fn crouched_bounds(&self, slot: Option<i64>) -> Option<Bounds>;
}

/// Per-client runtime cache seam: the `clients` map of
/// `createApplicationBotNavigation` (`CachedNavigation` entries) is
/// host-owned, because restored entries install host-side in
/// `NavigationCheckpointHost::restore_client_runtime`. The factory
/// composes the reuse / reusable kernels above over these
/// primitives. `quake-app` implements this.
pub trait NavigationClientCacheHost {
    /// All cached entries in insertion order.
    fn cached_clients(&self) -> Vec<CachedNavigationClient>;
    /// Fresh `new NavigationRuntime({ ...loaded.runtime.graph, profile },
    /// worldFor(player))` for `forClient` on a miss; the host keeps
    /// the per-client locomotion snapshot
    /// (`capturePlayerLocomotion`).
    fn create_client_runtime(
        &mut self,
        client: i64,
        profile: &NavigationProfile,
        selected: Option<i64>,
    ) -> Result<usize, String>;
    /// `restartRound` base rebuild (`worldFor(null)`); clears the
    /// client cache.
    fn rebuild_base_runtime(&mut self, profile: &NavigationProfile) -> Result<usize, String>;
    /// `playerLocomotionMatches(client, cached.locomotion)` against
    /// the host-kept snapshot.
    fn client_locomotion_matches(&self, client: i64) -> bool;
    /// `baseRuntime.checkpoint()` payload.
    fn base_checkpoint(&self) -> Value;
    /// One cached runtime's `checkpoint()` payload.
    fn client_checkpoint(&self, handle: usize) -> Value;
}

/// `BotMovementPrediction` pass-through for the prediction physics
/// seam. The factory's `predict_client_movement` reads only
/// `entity_num`, `origin`, and `velocity` for its routing; the
/// remaining fields ride the host's `predictApplicationBotMovement`
/// call untouched.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NavigationPredictionQuery {
    pub entity_num: i64,
    pub origin: Vec3,
    pub presence: i64,
    pub on_ground: bool,
    pub velocity: Vec3,
    pub command_move: Vec3,
    pub command_frames: i64,
    pub max_frames: i64,
    pub frame_time: f64,
    pub stop_events: i64,
    pub stop_area: i64,
    pub hit_box: Option<Bounds>,
    pub visualize: bool,
}

/// Prediction physics seam (`predictApplicationBotMovement` in
/// `quake-app`): runs the movement projection for the admitted
/// slot over the routed runtime handle. `quake-app` implements
/// this.
pub trait NavigationPredictionHost {
    fn run_prediction(
        &mut self,
        query: &NavigationPredictionQuery,
        player_slot: i64,
        runtime: usize,
    ) -> NavigationPrediction;
}

/// `players()` of `createApplicationBotNavigation`: the admitted
/// movement-player slots, with the `guestPlayers`
/// projection-cache maintenance on the Q3-guest branch (departed
/// guests pruned from `guest_cache`, projections filled on a
/// miss).
pub fn navigation_admitted_slots(
    host: &mut impl ApplicationBotNavigationHost,
    guest_cache: &mut Vec<i64>,
) -> Vec<i64> {
    if !host.has_q3_guest() {
        return host.host_player_slots();
    }
    let current = host.guest_player_slots();
    let evicted = guest_cache_evictions(guest_cache.as_slice(), &current);
    guest_cache.retain(|client| !evicted.contains(client));
    for client in &current {
        if guest_projection_missing(guest_cache.as_slice(), *client) {
            host.project_guest(*client);
            guest_cache.push(*client);
        }
    }
    current
}

/// `ApplicationBotNavigation`: the object returned by
/// `createApplicationBotNavigation` — the base runtime handle, the
/// initial profile, the captured initial bounds, the guest
/// projection-cache keys, and the host (player closures, runtime
/// caches, prediction physics). The `SelectedBotNavigation`
/// routing surface (area / reachability hooks) is host-owned in
/// `quake-bots`.
pub struct ApplicationBotNavigation<H> {
    host: H,
    base_runtime: usize,
    profile: NavigationProfile,
    standing_bounds: Bounds,
    crouched_bounds: Option<Bounds>,
    guest_cache: Vec<i64>,
}

impl<H> ApplicationBotNavigation<H>
where
    H: ApplicationBotNavigationHost
        + NavigationProfileHost
        + NavigationClientCacheHost
        + NavigationPredictionHost,
{
    /// `players()`: admitted movement-player slots.
    pub fn players(&mut self) -> Vec<i64> {
        navigation_admitted_slots(&mut self.host, &mut self.guest_cache)
    }

    /// `firstPlayer()`: `players()[0] ?? null`.
    pub fn first_player(&mut self) -> Option<i64> {
        self.players().into_iter().next()
    }

    /// `playerFor`: the admitted slot, else the not-admitted
    /// error.
    pub fn player_for(&mut self, client: i64) -> Result<i64, String> {
        let players = self.players();
        require_admitted_client(&players, client)
    }

    /// `get runtime()`: the live base runtime handle.
    pub fn runtime(&self) -> usize {
        self.base_runtime
    }

    /// The initial profile (the one the base runtime loaded with;
    /// used for the train connections and `crouchedBounds`).
    pub fn initial_profile(&self) -> &NavigationProfile {
        &self.profile
    }

    /// `forClient`: a matching cached runtime, else a fresh
    /// `new NavigationRuntime({ graph, profile }, worldFor(player))`.
    pub fn for_client(&mut self, client: i64) -> Result<usize, String> {
        let slot = self.player_for(client)?;
        if let Some(cached) = self
            .host
            .cached_clients()
            .into_iter()
            .find(|entry| entry.client == client)
        {
            if reuse_client_runtime(
                cached.player_slot == slot,
                self.host.client_locomotion_matches(client),
            ) {
                return Ok(cached.runtime);
            }
        }
        let profile = bot_navigation_profile(self.host.movement_kind(Some(slot)));
        self.host
            .create_client_runtime(client, &profile, Some(slot))
    }

    /// `restartRound()`: reselect the first admission (or the
    /// template), rebuild the base over `worldFor(null)`, drop the
    /// client cache.
    pub fn restart_round(&mut self) -> Result<(), String> {
        let first = self.first_player();
        let profile = bot_navigation_profile(self.host.movement_kind(first));
        self.base_runtime = self.host.rebuild_base_runtime(&profile)?;
        Ok(())
    }

    /// `checkpoint()`: version 1, base payload, ordered per-client
    /// entries whose `reusable` flag is the still-admitted /
    /// same-player / locomotion-matching gate.
    pub fn checkpoint(&mut self) -> ApplicationBotNavigationCheckpoint {
        let players = self.players();
        let base = self.host.base_checkpoint();
        let mut entries = Vec::new();
        for cached in self.host.cached_clients() {
            let current_is_cached = players
                .iter()
                .any(|slot| *slot == cached.client && *slot == cached.player_slot);
            let reusable = checkpoint_reusable(
                current_is_cached,
                self.host.client_locomotion_matches(cached.client),
            );
            entries.push(NavigationCheckpointClient {
                client: cached.client,
                reusable,
                runtime: self.host.client_checkpoint(cached.runtime),
            });
        }
        ApplicationBotNavigationCheckpoint::new(base, entries)
    }

    /// `restoreCheckpoint()`: SaveReader decode + remap
    /// validation, then the `NavigationCheckpointHost` apply order
    /// (base first, per-client admit-then-restore). The host
    /// replaces its client cache with the restored entries; the
    /// guest projection cache is untouched.
    pub fn restore_checkpoint(
        &mut self,
        value: &Value,
        remap_client: &dyn Fn(i64) -> i64,
    ) -> Result<(), String>
    where
        H: NavigationCheckpointHost,
    {
        let plan = plan_checkpoint_restore(value, remap_client)?;
        self.host.restore_base_runtime(&plan.base)?;
        for entry in &plan.clients {
            if entry.reusable {
                self.host.admit_client(entry.client)?;
            }
            self.host
                .restore_client_runtime(entry.client, entry.reusable, &entry.runtime)?;
        }
        Ok(())
    }

    /// `crouchedBounds`: the captured initial crouched body, else
    /// the standing body.
    pub fn crouched_bounds(&self) -> Bounds {
        crouched_or_standing_bounds(self.crouched_bounds, self.standing_bounds)
    }

    /// `travelWeapon` (`() => null`).
    pub fn travel_weapon(&self) -> Option<i64> {
        travel_weapon()
    }

    /// `predictClientMovement`: the probe routes through the first
    /// admission's runtime (entity `-1` and below carry no owner);
    /// with no admission the probe holds its origin. Everything
    /// else runs the physics through the prediction host over its
    /// own per-client runtime. The not-admitted error surfaces for
    /// unadmitted non-probe entities (`playerFor`).
    pub fn predict_client_movement(
        &mut self,
        query: &NavigationPredictionQuery,
    ) -> Result<NavigationPrediction, String> {
        if is_navigation_probe(query.entity_num) {
            let anyone = self.first_player();
            let Some(runtime_client) = prediction_runtime_client(query.entity_num, anyone) else {
                return Ok(probe_prediction(query.origin, query.velocity));
            };
            let runtime = self.for_client(runtime_client)?;
            return Ok(self.host.run_prediction(query, runtime_client, runtime));
        }
        let runtime = self.for_client(query.entity_num)?;
        Ok(self.host.run_prediction(query, query.entity_num, runtime))
    }
}

/// `createApplicationBotNavigation`: recipe guard, first
/// admission (or the locomotion template), initial profile and
/// bounds, `loadNavigation` over the map identity and bytes, and
/// the returned navigation object. The TS `worldFor(firstPlayer())`
/// selection rides the loader and per-client runtime seams.
pub fn create_application_bot_navigation<H>(
    mut host: H,
    options: ApplicationBotNavigationOptions,
) -> Result<ApplicationBotNavigation<H>, String>
where
    H: ApplicationBotNavigationHost
        + NavigationLoadHost
        + NavigationProfileHost
        + NavigationClientCacheHost
        + NavigationPredictionHost,
{
    check_recipe_match(&options.content_recipe, &options.simulation_recipe)?;
    let mut guest_cache: Vec<i64> = Vec::new();
    let first = navigation_admitted_slots(&mut host, &mut guest_cache)
        .into_iter()
        .next();
    let profile = bot_navigation_profile(host.movement_kind(first));
    let standing_bounds = host.standing_bounds(first);
    let crouched_bounds = host.crouched_bounds(first);
    let map = navigation_map_identity(
        &options.requested_map_path,
        &options.map_format,
        &options.map_digest,
    );
    let base_runtime = host.load_navigation(
        &map,
        &options.map_bytes,
        options.navigation_content.as_deref(),
    )?;
    Ok(ApplicationBotNavigation {
        host,
        base_runtime,
        profile,
        standing_bounds,
        crouched_bounds,
        guest_cache,
    })
}

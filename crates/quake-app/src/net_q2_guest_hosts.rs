// NEEDS-LIB-REGISTRATION: add `pub mod net_q2_guest_hosts;` to lib.rs (Wire step)
// SPDX-License-Identifier: GPL-2.0-or-later
//! Native Q2 guest server hosts (classic + rerelease).
//! Port of `src/app/bootstrap/simulation/network-q2-guest.ts`
//! (`createClassicQ2ApplicationServerHost`), `src/app/bootstrap/simulation/
//! network-q2-rerelease-native.ts` (`createRereleaseNativeQ2ApplicationServerHost`,
//! `createRereleaseNativeMessageTranscoder`) over the `createQ2GuestHostCore`
//! kernel (`crate::q2_guest_host::Q2GuestHostCore`): protocol gates,
//! server-variable/configstring setup, admission, gamestate/baselines,
//! per-player frame filtering, observe/message routing, command input and
//! macro expansion. Classic origins are `originEighths / 8`; rerelease
//! origins are floats. Frame numeric uses the caller-supplied
//! `NumericOperations` (binary32 per-operation rounding).

use std::collections::{BTreeMap, HashSet};

use quake_content::q2_player::{q2_userinfo, userinfo_get};
use quake_contracts::identity::{ActorId, ClientId};
use quake_contracts::math::Vec3;
use quake_contracts::scene::BspNode;
use quake_core::command_text::{expand_command_macros, CommandTextMode};
use quake_core::cvars::CvarRegistry;
use quake_core::md4::block_checksum;
use quake_core::numeric::NumericOperations;
use quake_network::endpoint::{address_key, NetworkAddress};
use quake_network::kex_usercmd::Usercmd;
use quake_network::q2_adapters::{
    from_q2_entity, from_q2_player, from_q2_rerelease_player, to_q2_command,
    to_q2_rerelease_command, ContractQ2Command, ContractQ2Entity, ContractQ2Player,
    ContractQ2RereleaseCommand, ContractQ2RereleaseEntity, ContractQ2RereleasePlayer,
};
use quake_network::q2_channel::{Q2ChannelProtocol, Q2ChannelProtocolKind};
use quake_network::q2_server_messages::{
    encode_q2_server_event, Q2ServerEvent, Q2ServerMessageOptions, Q2ServerMessageReader,
};
use quake_network::q2_vanilla::{Q2EntityState, Q2PlayerState};

use crate::net_downloads_app::Q2ApplicationDownloads;
use crate::net_q2_client::{q2_application_layout, Q2ApplicationLayout};
use crate::network_guest_core::{q2_game_callback, Q2GameCallbackError};
use crate::q2_guest_host::{
    Q2ApplicationPlayer, Q2GuestAudience, Q2GuestAudienceScope, Q2GuestDialect, Q2GuestHostCore,
    Q2GuestScene, Q2GuestVisibilityScope, Q2GuestWorld,
};
use crate::sim_guest_services::{ClassicGuestAudience, ClassicGuestMessage, RereleaseGuestMessage};

// ---------------------------------------------------------------------------
// Protocol gates and layout helpers
// ---------------------------------------------------------------------------

/// Classic gate (`protocol.kind === "q2-classic"`).
pub fn classic_protocol_gate(protocol: &Q2ChannelProtocol) -> Result<(), String> {
    if protocol.kind != Q2ChannelProtocolKind::Classic {
        return Err("Classic guest server requires protocol 34".to_string());
    }
    Ok(())
}

/// Rerelease gate (`q2-rerelease` or `q2-kex`).
pub fn rerelease_protocol_gate(protocol: &Q2ChannelProtocol) -> Result<(), String> {
    if !matches!(
        protocol.kind,
        Q2ChannelProtocolKind::Rerelease | Q2ChannelProtocolKind::Kex
    ) {
        return Err("Rerelease guest server requires protocol1038 or KEX2023".to_string());
    }
    Ok(())
}

/// Strip `maps/` + `.bsp` from a guest map path (TS `map` derivation).
pub fn strip_map_path(map_path: &str) -> String {
    let mut map = map_path;
    if let Some(stripped) = map.strip_prefix("maps/") {
        map = stripped;
    }
    if let Some(stripped) = map.strip_suffix(".bsp") {
        map = stripped;
    }
    map.to_string()
}

/// Last segment of a content directory (`gamedir` derivation).
pub fn gamedir_last_segment(content_dir: &str) -> String {
    content_dir
        .split('/')
        .next_back()
        .unwrap_or("baseq2")
        .to_string()
}

/// Join a parsed userinfo table back to the `\key\value` string.
pub fn join_userinfo(info: &[(String, String)]) -> String {
    info.iter()
        .map(|(key, value)| format!("\\{key}\\{value}"))
        .collect()
}

/// `Map.set` over a userinfo table: overwrite in place or append.
pub fn set_userinfo(info: &mut Vec<(String, String)>, key: &str, value: String) {
    if let Some(entry) = info.iter_mut().find(|(k, _)| k == key) {
        entry.1 = value;
    } else {
        info.push((key.to_string(), value));
    }
}

/// KEX seat-suffix fold (TS `network-q2-rerelease-native.ts` admit): a
/// `name_<seat>` entry overwrites/inserts `name` with its value while the
/// suffixed key itself stays in the table.
pub fn fold_kex_seat_suffix(info: &mut Vec<(String, String)>, split_seat: Option<u32>) {
    let suffix = format!("_{}", split_seat.unwrap_or(0));
    let original = info.clone();
    for (key, value) in &original {
        if let Some(base) = key.strip_suffix(suffix.as_str()) {
            let base = base.to_string();
            let value = value.clone();
            set_userinfo(info, &base, value);
        }
    }
}

/// Classic configstring indices (`network-q2-guest.ts` literals).
pub const CLASSIC_MAP_CHECKSUM_INDEX: i32 = 31;
/// Classic max-clients configstring index.
pub const CLASSIC_MAX_CLIENTS_INDEX: i32 = 30;
/// Classic air-accelerate configstring index.
pub const CLASSIC_AIR_ACCELERATE_INDEX: i32 = 29;

// ---------------------------------------------------------------------------
// World + scene seams (caller-implemented over the guest world)
// ---------------------------------------------------------------------------

/// Classic connect result (`world.connect` allowed/userinfo pair).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicConnectResult {
    pub allowed: bool,
    pub userinfo: String,
}

/// Classic entity visibility info (`world.entityInfo` subset).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicEntityInfo {
    pub headnode: i32,
    pub areas: [i32; 2],
    pub clusters: Option<Vec<i32>>,
    pub first_cluster: i32,
    pub owner_slot: Option<i32>,
}

/// Classic guest world surface used by the classic server host.
/// `ClassicGuestWorld` from `classic-guest-world.ts` is the caller
/// implementation; entity/player state is the `ContractQ2*` semantic
/// shape `classic-guest-services.ts` projects.
pub trait ClassicQ2GuestWorld: Q2GuestWorld {
    fn connect(
        &mut self,
        source_entity: i32,
        userinfo: &str,
    ) -> Result<ClassicConnectResult, String>;
    fn disconnect_source(&mut self, source_entity: i32);
    fn think(&mut self, source_entity: i32, command: &ContractQ2Command);
    fn player_state(&self, source_entity: i32) -> ContractQ2Player;
    fn entity_states(&self) -> Vec<ContractQ2Entity>;
    fn entity_info(&self, source_entity: i32) -> ClassicEntityInfo;
    fn configstrings(&self) -> BTreeMap<i32, String>;
    fn raw_messages(&mut self) -> Vec<ClassicGuestMessage>;
    fn set_configstring(&mut self, index: i32, value: &str);
}

/// Rerelease connect result.
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseConnectResult {
    pub allowed: bool,
    pub userinfo: String,
}

/// Rerelease entity visibility info (adds `serverFlags` for the `1024`
/// bypass leg).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseEntityInfo {
    pub headnode: i32,
    pub areas: [i32; 2],
    pub clusters: Option<Vec<i32>>,
    pub first_cluster: i32,
    pub owner_slot: Option<i32>,
    pub server_flags: i32,
}

/// Rerelease guest world surface (`RereleaseGuestWorld` from
/// `rerelease-guest-world.ts`): float player origins, 64-bit effects,
/// social identity on connect.
pub trait RereleaseQ2GuestWorld: Q2GuestWorld {
    fn connect(
        &mut self,
        source_entity: i32,
        userinfo: &str,
        social_id: &str,
        from_old: bool,
    ) -> Result<RereleaseConnectResult, String>;
    fn disconnect_source(&mut self, source_entity: i32);
    fn think(&mut self, source_entity: i32, command: &ContractQ2RereleaseCommand);
    fn player_state(&self, source_entity: i32) -> ContractQ2RereleasePlayer;
    fn entity_states(&self) -> Vec<ContractQ2RereleaseEntity>;
    fn entity_info(&self, source_entity: i32) -> RereleaseEntityInfo;
    fn configstrings(&self) -> BTreeMap<i32, String>;
    fn raw_messages(&mut self) -> Vec<RereleaseGuestMessage>;
    fn set_configstring(&mut self, index: i32, value: &str);
    fn frame_milliseconds(&self) -> f64;
}

/// Frame scene surface: BSP queries plus box-leaf enumeration and area
/// bits. The caller implements this over the shared scene collision
/// queries (`SharedSceneQueries` in TS).
pub trait Q2GuestFrameScene: Q2GuestScene {
    fn box_leaves(&self, min: Vec3, max: Vec3, limit: usize) -> Vec<u32>;
    fn area_bits(&self, area: i32) -> Vec<u8>;
}

/// Session seam (`options.session` + `simulation.registerQ2NativeClient`
/// + `observeClientCommand` legs).
pub trait Q2GuestSession {
    fn create_client(&mut self, slot: i32, loopback: bool) -> ClientId;
    fn close_client(&mut self, client: &ClientId);
    fn register_native_client(&mut self, client: &ClientId) -> ActorId;
    fn observe_classic(
        &mut self,
        actor: &ActorId,
        client: &ClientId,
        sequence: u32,
        command: &ContractQ2Command,
    );
    fn observe_rerelease(
        &mut self,
        actor: &ActorId,
        client: &ClientId,
        sequence: u32,
        command: &ContractQ2RereleaseCommand,
    );
    fn disconnect_simulation(&mut self, actor: &ActorId) -> Result<(), String>;
}

/// Rerelease social identity owner (`options.playerIdentity` leg).
pub trait RereleasePlayerIdentity {
    fn bind(&mut self, client: &ClientId, seat: u32, social_id: &str) -> Result<(), String>;
    fn unbind(&mut self, client: &ClientId);
}

// ---------------------------------------------------------------------------
// Shared projections
// ---------------------------------------------------------------------------

fn classic_audience(audience: &ClassicGuestAudience) -> Q2GuestAudience {
    match audience {
        ClassicGuestAudience::Unicast { slot } => Q2GuestAudience::Unicast { slot: *slot },
        ClassicGuestAudience::Multicast { origin, scope } => {
            let origin = Vec3 {
                x: origin[0] as f32,
                y: origin[1] as f32,
                z: origin[2] as f32,
            };
            let scope = match scope.as_str() {
                "all" => Q2GuestAudienceScope::All,
                "phs" => Q2GuestAudienceScope::Phs,
                _ => Q2GuestAudienceScope::Pvs,
            };
            Q2GuestAudience::Multicast { origin, scope }
        }
    }
}

fn component_min(origin: Vec3, delta: f32, numeric: &NumericOperations) -> Vec3 {
    Vec3 {
        x: numeric.subtract(origin.x, delta),
        y: numeric.subtract(origin.y, delta),
        z: numeric.subtract(origin.z, delta),
    }
}

fn component_max(origin: Vec3, delta: f32, numeric: &NumericOperations) -> Vec3 {
    Vec3 {
        x: numeric.add(origin.x, delta),
        y: numeric.add(origin.y, delta),
        z: numeric.add(origin.z, delta),
    }
}

/// Neighbor clusters in the ±8 box around `origin` (64-leaf limit).
pub fn neighbor_clusters<S: Q2GuestFrameScene>(
    scene: &S,
    origin: Vec3,
    numeric: &NumericOperations,
) -> Vec<i32> {
    let min = component_min(origin, 8.0, numeric);
    let max = component_max(origin, 8.0, numeric);
    let mut clusters: Vec<i32> = Vec::new();
    for leaf in scene.box_leaves(min, max, 64) {
        let cluster = scene.leaf_cluster(leaf);
        if !clusters.contains(&cluster) {
            clusters.push(cluster);
        }
    }
    clusters
}

/// Classic view origin: `originEighths / 8 + viewOffset` under numeric.
pub fn classic_view_origin(numeric: &NumericOperations, state: &ContractQ2Player) -> Vec3 {
    let eighth = |value: i32| numeric.divide(value as f32, 8.0);
    Vec3 {
        x: numeric.add(eighth(state.origin_eighths[0]), state.view.view_offset[0]),
        y: numeric.add(eighth(state.origin_eighths[1]), state.view.view_offset[1]),
        z: numeric.add(eighth(state.origin_eighths[2]), state.view.view_offset[2]),
    }
}

/// Rerelease view origin: float `origin + viewOffset`.
pub fn rerelease_view_origin(
    numeric: &NumericOperations,
    state: &ContractQ2RereleasePlayer,
) -> Vec3 {
    Vec3 {
        x: numeric.add(state.origin[0], state.view.view_offset[0]),
        y: numeric.add(state.origin[1], state.view.view_offset[1]),
        z: numeric.add(state.origin[2], state.view.view_offset[2]),
    }
}

/// Distance under numeric (classic/rerelease parity).
pub fn numeric_distance(numeric: &NumericOperations, a: Vec3, b: Vec3) -> f32 {
    let dx = numeric.subtract(a.x, b.x);
    let dy = numeric.subtract(a.y, b.y);
    let dz = numeric.subtract(a.z, b.z);
    numeric.square_root(numeric.add(
        numeric.add(numeric.multiply(dx, dx), numeric.multiply(dy, dy)),
        numeric.multiply(dz, dz),
    ))
}

/// Sound attenuation leg (rerelease frame): returns `(attenuation, cutoff)`.
/// `-1` is silent, positive (except `3`) scales by `0.0006`, else `0.003`.
pub fn sound_attenuation(loop_attenuation: i32) -> (f32, bool) {
    if loop_attenuation == -1 {
        (0.0, true)
    } else if loop_attenuation > 0 && loop_attenuation != 3 {
        ((loop_attenuation as f32) * 0.0006, false)
    } else {
        (0.003, false)
    }
}

#[allow(dead_code)]
fn aggregate_failures(failures: Vec<String>, context: &str) -> Result<(), String> {
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!("{context}: {}", failures.join("; ")))
    }
}

// ---------------------------------------------------------------------------
// Classic host (API 3)
// ---------------------------------------------------------------------------

/// Admission input subset (`Q2ApplicationAdmission` request leg).
#[derive(Clone, Debug, PartialEq)]
pub struct ClassicAdmissionRequest {
    pub userinfo: String,
}

/// Admission outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum ClassicAdmission {
    Accepted { player: Q2ApplicationPlayer },
    Rejected { reason: String },
}

/// Gamestate projection (`gameState` leg).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2GuestGameState {
    pub server_count: i32,
    pub attract_loop: bool,
    pub gamedir: String,
    pub client_number: i32,
    pub level_name: String,
    pub server_state: i32,
    pub server_fps: f64,
    pub config_strings: BTreeMap<i32, String>,
    pub baselines: BTreeMap<i32, Q2EntityState>,
}

/// Frame projection (`frame` leg).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2GuestFrame {
    pub server_frame: i32,
    pub delta_frame: i32,
    pub suppressed_count: i32,
    pub area_bits: Vec<u8>,
    pub player: Q2PlayerState,
    pub entities: Vec<Q2EntityState>,
}

/// Classic Q2 guest server host over [`Q2GuestHostCore`] (API 3).
pub struct ClassicQ2GuestHost<W, S> {
    core: Q2GuestHostCore<W, S>,
    numeric: NumericOperations,
    protocol: Q2ChannelProtocol,
    gamedir: String,
    downloads: Box<dyn Q2ApplicationDownloads>,
    messages: Vec<ClassicGuestMessage>,
    local_messages: Vec<ClassicGuestMessage>,
    progressed_messages: Vec<ClassicGuestMessage>,
    local_recipients: HashSet<u32>,
}

impl<W, S> ClassicQ2GuestHost<W, S>
where
    W: ClassicQ2GuestWorld,
    S: Q2GuestFrameScene,
{
    /// `createClassicQ2ApplicationServerHost` construction + server
    /// variable/configstring setup: protocol gate, `registerServerVariables
    /// ("34")`, checksum at 31, max clients at 30, air accelerate at 29.
    pub fn new(
        world: W,
        scene: S,
        cvars: CvarRegistry,
        geometry: Vec<BspNode>,
        max_clients: usize,
        map_path: &str,
        map_bytes: &[u8],
        content_dir: &str,
        protocol: Q2ChannelProtocol,
        numeric: NumericOperations,
        downloads: Box<dyn Q2ApplicationDownloads>,
    ) -> Result<Self, String> {
        classic_protocol_gate(&protocol)?;
        let map = strip_map_path(map_path);
        let mut core = Q2GuestHostCore::new(
            world,
            scene,
            cvars,
            geometry,
            max_clients,
            map.clone(),
            Q2GuestDialect::Classic,
        );
        core.register_server_variables("34");
        let checksum = block_checksum(map_bytes).to_string();
        let max_clients_text = max_clients.to_string();
        let air = core.cvars.variable_string("sv_airaccelerate");
        core.world
            .set_configstring(CLASSIC_MAP_CHECKSUM_INDEX, &checksum);
        core.world
            .set_configstring(CLASSIC_MAX_CLIENTS_INDEX, &max_clients_text);
        core.world
            .set_configstring(CLASSIC_AIR_ACCELERATE_INDEX, &air);
        Ok(Self {
            core,
            numeric,
            protocol,
            gamedir: gamedir_last_segment(content_dir),
            downloads,
            messages: Vec::new(),
            local_messages: Vec::new(),
            progressed_messages: Vec::new(),
            local_recipients: HashSet::new(),
        })
    }

    pub fn protocol(&self) -> Q2ChannelProtocol {
        self.protocol
    }

    pub fn max_clients(&self) -> usize {
        self.core.max_clients
    }

    pub fn core(&self) -> &Q2GuestHostCore<W, S> {
        &self.core
    }

    pub fn core_mut(&mut self) -> &mut Q2GuestHostCore<W, S> {
        &mut self.core
    }

    pub fn downloads(&self) -> &dyn Q2ApplicationDownloads {
        &*self.downloads
    }

    fn native_state(&self, player: &Q2ApplicationPlayer) -> Result<ContractQ2Player, String> {
        self.core.require_player(player)?;
        Ok(self.core.world.player_state(player.source_entity))
    }

    fn view_origin(&self, player: &Q2ApplicationPlayer) -> Result<Vec3, String> {
        let state = self.native_state(player)?;
        Ok(classic_view_origin(&self.numeric, &state))
    }

    fn player_messages(
        &self,
        player: &Q2ApplicationPlayer,
        incoming: &[ClassicGuestMessage],
    ) -> Result<Vec<ClassicGuestMessage>, String> {
        self.core.require_player(player)?;
        let mut out = Vec::new();
        for message in incoming {
            let audience = classic_audience(&message.audience);
            if self.core.audience_includes(player, audience)? {
                out.push(message.clone());
            }
        }
        Ok(out)
    }

    /// `admit`: free slot, guest connect, session client registration.
    pub fn admit(
        &mut self,
        from: &NetworkAddress,
        request: &ClassicAdmissionRequest,
        session: &mut dyn Q2GuestSession,
    ) -> Result<ClassicAdmission, Q2GameCallbackError> {
        q2_game_callback(|| -> Result<ClassicAdmission, String> {
            let Some(slot) = self.core.free_slot() else {
                return Ok(ClassicAdmission::Rejected {
                    reason: "Server is full".to_string(),
                });
            };
            let client = session.create_client(slot, false);
            let mut info = q2_userinfo(&request.userinfo);
            set_userinfo(&mut info, "ip", address_key(from, true));
            let joined = join_userinfo(&info);
            let result = match self.core.world.connect(slot + 1, &joined) {
                Ok(result) => result,
                Err(error) => {
                    session.close_client(&client);
                    return Err(error);
                }
            };
            if !result.allowed {
                session.close_client(&client);
                let reason = userinfo_get(&q2_userinfo(&result.userinfo), "rejmsg")
                    .unwrap_or("Connection refused")
                    .to_string();
                return Ok(ClassicAdmission::Rejected { reason });
            }
            let actor = session.register_native_client(&client);
            let player = Q2ApplicationPlayer {
                client,
                actor,
                source_entity: slot + 1,
            };
            self.core.register_player(player.clone());
            Ok(ClassicAdmission::Accepted { player })
        })
    }

    /// `disconnect` with the session simulation leg aggregated.
    pub fn disconnect(
        &mut self,
        player: &Q2ApplicationPlayer,
        session: &mut dyn Q2GuestSession,
    ) -> Result<(), Q2GameCallbackError> {
        q2_game_callback(|| {
            self.core.require_player(player)?;
            let session_ref = std::cell::RefCell::new(session);
            let sim_disconnect =
                |actor: &ActorId| session_ref.borrow_mut().disconnect_simulation(actor);
            let close_client = |client: &ClientId| {
                session_ref.borrow_mut().close_client(client);
                Ok(())
            };
            self.core
                .disconnect(player, sim_disconnect, close_client, None)?;
            Ok(())
        })
    }

    /// `gameState`: static server data + configstrings + filtered baselines.
    pub fn game_state(&self, player: &Q2ApplicationPlayer) -> Result<Q2GuestGameState, String> {
        self.core.require_player(player)?;
        let configs = self.core.world.configstrings();
        let mut baselines: BTreeMap<i32, Q2EntityState> = BTreeMap::new();
        for state in self.core.world.entity_states() {
            if state.model_indexes.iter().any(|index| *index != 0)
                || state.sound != 0
                || state.effects != 0
            {
                baselines.insert(state.number as i32, from_q2_entity(&state));
            }
        }
        let level_name = configs
            .get(&0)
            .cloned()
            .unwrap_or_else(|| self.core.map.clone());
        Ok(Q2GuestGameState {
            server_count: 1,
            attract_loop: false,
            gamedir: self.gamedir.clone(),
            client_number: player.source_entity - 1,
            level_name,
            server_state: 2,
            server_fps: 10.0,
            config_strings: configs,
            baselines,
        })
    }

    /// `frame`: PVS/PHS + area/distance filtering against the wave state.
    pub fn frame(
        &self,
        player: &Q2ApplicationPlayer,
        server_frame: i32,
    ) -> Result<Q2GuestFrame, String> {
        self.core.require_player(player)?;
        let origin = self.view_origin(player)?;
        let leaf = self.core.scene.point_leaf(origin);
        let area = self.core.scene.leaf_area(leaf);
        let cluster = self.core.scene.leaf_cluster(leaf);
        let clusters = neighbor_clusters(&self.core.scene, origin, &self.numeric);
        let mut entities: Vec<Q2EntityState> = Vec::new();
        for state in self.core.world.entity_states() {
            let has_model = state.model_indexes.iter().any(|index| *index != 0);
            if !has_model && state.effects == 0 && state.sound == 0 && state.event == 0 {
                continue;
            }
            let info = self.core.world.entity_info(state.number as i32);

            let visible: bool = if state.number as i32 == player.source_entity {
                true
            } else if !self.core.scene.areas_connected(area, info.areas[0])
                && (info.areas[1] == 0 || !self.core.scene.areas_connected(area, info.areas[1]))
            {
                continue;
            } else if (state.render_effects & 128) != 0 {
                self.core.scene.cluster_visible(
                    cluster,
                    info.first_cluster,
                    Q2GuestVisibilityScope::Phs,
                )
            } else {
                let gate = match &info.clusters {
                    None => self.core.headnode_visible(
                        info.headnode,
                        &clusters,
                        Q2GuestVisibilityScope::Pvs,
                    )?,
                    Some(targets) => targets.iter().any(|target| {
                        clusters.iter().any(|from| {
                            self.core.scene.cluster_visible(
                                *from,
                                *target,
                                Q2GuestVisibilityScope::Pvs,
                            )
                        })
                    }),
                };
                if !gate {
                    continue;
                }
                let distance = numeric_distance(
                    &self.numeric,
                    origin,
                    Vec3 {
                        x: state.origin[0],
                        y: state.origin[1],
                        z: state.origin[2],
                    },
                );
                state.model_indexes[0] != 0 || distance <= 400.0
            };
            if !visible {
                continue;
            }
            let mut wire = from_q2_entity(&state);
            if info.owner_slot == Some(player.source_entity) {
                wire.solid = 0;
            }
            entities.push(wire);
        }
        let player_wire = from_q2_player(&self.native_state(player)?)?;
        Ok(Q2GuestFrame {
            server_frame,
            delta_frame: -1,
            suppressed_count: 0,
            area_bits: self.core.scene.area_bits(area),
            player: player_wire,
            entities,
        })
    }

    /// `observe`: air-accelerate sync + message buffers.
    pub fn observe(&mut self) {
        let air = self.core.cvars.variable_string("sv_airaccelerate");
        if self
            .core
            .world
            .configstrings()
            .get(&CLASSIC_AIR_ACCELERATE_INDEX)
            != Some(&air)
        {
            self.core
                .world
                .set_configstring(CLASSIC_AIR_ACCELERATE_INDEX, &air);
        }
        self.local_recipients.clear();
        self.local_messages = self.core.world.raw_messages();
        let mut messages = Vec::new();
        messages.extend(self.progressed_messages.iter().cloned());
        messages.extend(self.local_messages.iter().cloned());
        self.messages = messages;
        self.progressed_messages.clear();
    }

    /// `observeProgress`: buffer local messages into the progressed queue.
    pub fn observe_progress(&mut self) {
        self.local_recipients.clear();
        self.local_messages = self.core.world.raw_messages();
        self.progressed_messages
            .extend(self.local_messages.iter().cloned());
    }

    /// `localMessages`: one delivery per recipient.
    pub fn local_messages(
        &mut self,
        player: &Q2ApplicationPlayer,
    ) -> Result<Vec<ClassicGuestMessage>, String> {
        self.core.require_player(player)?;
        if self.local_recipients.contains(&player.client.slot()) {
            return Ok(Vec::new());
        }
        self.local_recipients.insert(player.client.slot());
        self.player_messages(player, &self.local_messages)
    }

    pub fn note_local_delivered(&mut self, player: &Q2ApplicationPlayer) {
        self.local_recipients.insert(player.client.slot());
    }

    /// `rawMessages`: audience-filtered accumulated messages.
    pub fn raw_messages(
        &self,
        player: &Q2ApplicationPlayer,
    ) -> Result<Vec<ClassicGuestMessage>, String> {
        self.player_messages(player, &self.messages)
    }

    /// `events`: no classic guest events.
    pub fn events(&self) -> Vec<Q2ServerEvent> {
        Vec::new()
    }

    /// `input`: wire user command through simulation observation.
    pub fn input(
        &mut self,
        player: &Q2ApplicationPlayer,
        wire: &Usercmd,
        sequence: u32,
        session: &mut dyn Q2GuestSession,
    ) -> Result<(), Q2GameCallbackError> {
        q2_game_callback(|| {
            self.core.require_player(player)?;
            let command = to_q2_command(wire);
            session.observe_classic(&player.actor, &player.client, sequence, &command);
            self.core.world.think(player.source_entity, &command);
            Ok(())
        })
    }

    /// `expandClientCommand`: `$cvar` expansion over the host cvars.
    pub fn expand_client_command(
        &mut self,
        text: &str,
        print: &mut dyn FnMut(String),
    ) -> Option<String> {
        let cvars = &self.core.cvars;
        expand_command_macros(
            text,
            |name| cvars.variable_string(name),
            print,
            CommandTextMode::Source,
        )
    }

    /// `supportsSourceWire` host leg (shared surface).
    pub fn supports_source_wire(
        &self,
        readiness: crate::q2_guest_host::Q2GuestSourceWireReadiness,
    ) -> crate::q2_guest_host::Q2GuestSourceWireSupport {
        self.core.supports_source_wire(readiness)
    }

    /// `discovery.status` host leg.
    pub fn discovery_status(&self) -> crate::q2_guest_host::Q2GuestDiscoveryStatus {
        self.core.discovery_status()
    }

    /// `discovery.info` host leg.
    pub fn discovery_info(&self) -> crate::q2_guest_host::Q2GuestDiscoveryInfo {
        self.core.discovery_info()
    }

    /// `carriedPlayer` host leg: re-registers a carried client/actor.
    pub fn carried_player(&mut self, client: ClientId, actor: ActorId) -> Q2ApplicationPlayer {
        self.core.carried_player(client, actor)
    }

    /// `begin` host leg.
    pub fn begin(&mut self, player: &Q2ApplicationPlayer) -> Result<(), String> {
        self.core.begin(player)
    }

    /// `userinfo` host leg.
    pub fn userinfo(&mut self, player: &Q2ApplicationPlayer, value: &str) -> Result<(), String> {
        self.core.userinfo(player, value)
    }

    /// `command` host leg (tokenized `commandText` core).
    pub fn command(
        &mut self,
        player: &Q2ApplicationPlayer,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        self.core.command(player, name, args)
    }

    /// `commandText` host leg.
    pub fn command_text(&mut self, player: &Q2ApplicationPlayer, text: &str) -> Result<(), String> {
        self.core.command_text(player, text)
    }
}

// ---------------------------------------------------------------------------
// Rerelease native host (API 2023)
// ---------------------------------------------------------------------------

/// Admission input subset (rerelease: userinfo + split seat + social ids).
#[derive(Clone, Debug, PartialEq)]
pub struct RereleaseAdmissionRequest {
    pub userinfo: String,
    pub split_seat: Option<u32>,
    pub social_ids: Vec<String>,
}

/// Admission outcome.
#[derive(Clone, Debug, PartialEq)]
pub enum RereleaseAdmission {
    Accepted { player: Q2ApplicationPlayer },
    Rejected { reason: String },
}

/// Message transcoder: 1038 game bytes to the wire protocol bytes.
pub struct RereleaseNativeTranscoder {
    reader: Q2ServerMessageReader,
    protocol: Q2ChannelProtocol,
}

impl RereleaseNativeTranscoder {
    /// `createRereleaseNativeMessageTranscoder`: rendezvous over the
    /// rerelease 1038 reader with rerelease limits.
    pub fn new(protocol: Q2ChannelProtocol) -> Result<Self, String> {
        rerelease_protocol_gate(&protocol)?;
        let options = Q2ServerMessageOptions::new(12448, 256)?;
        let reader = Q2ServerMessageReader::new(
            Q2ChannelProtocol {
                kind: Q2ChannelProtocolKind::Rerelease,
                version: 1038,
            },
            options,
        );
        Ok(Self { reader, protocol })
    }

    /// Decode 1038 records and re-encode for the wire protocol.
    /// Engine-owned `frame`/`private` records are rejected.
    pub fn transcode(&mut self, bytes: &[u8]) -> Result<Vec<u8>, String> {
        let records = self.reader.read(bytes)?;
        let mut out: Vec<u8> = Vec::new();
        for record in &records {
            match &record.event {
                Q2ServerEvent::Frame { .. } | Q2ServerEvent::Private { .. } => {
                    let kind = match &record.event {
                        Q2ServerEvent::Frame { .. } => "frame",
                        _ => "private",
                    };
                    return Err(format!(
                        "Native game emitted an unsupported engine-owned {kind} message"
                    ));
                }
                event => {
                    let encoded = encode_q2_server_event(self.protocol, event)?;
                    out.extend_from_slice(&encoded);
                }
            }
        }
        Ok(out)
    }
}

struct WireMessage {
    source: RereleaseGuestMessage,
    wire: RereleaseGuestMessage,
}

/// Rerelease native Q2 guest server host over [`Q2GuestHostCore`].
pub struct RereleaseNativeGuestHost<W, S> {
    core: Q2GuestHostCore<W, S>,
    numeric: NumericOperations,
    protocol: Q2ChannelProtocol,
    layout: Q2ApplicationLayout,
    gamedir: String,
    transcoder: RereleaseNativeTranscoder,
    downloads: Box<dyn Q2ApplicationDownloads>,
    identity: Option<Box<dyn RereleasePlayerIdentity>>,
    messages: Vec<WireMessage>,
    local_messages: Vec<WireMessage>,
    progressed_messages: Vec<WireMessage>,
    local_recipients: HashSet<u32>,
}

impl<W, S> RereleaseNativeGuestHost<W, S>
where
    W: RereleaseQ2GuestWorld,
    S: Q2GuestFrameScene,
{
    /// `createRereleaseNativeQ2ApplicationServerHost` construction:
    /// protocol gate, layout, server variables, configstrings at the
    /// layout indices, and the message transcoder.
    pub fn new(
        world: W,
        scene: S,
        cvars: CvarRegistry,
        geometry: Vec<BspNode>,
        max_clients: usize,
        map_path: &str,
        map_bytes: &[u8],
        content_dir: &str,
        protocol: Q2ChannelProtocol,
        numeric: NumericOperations,
        downloads: Box<dyn Q2ApplicationDownloads>,
        identity: Option<Box<dyn RereleasePlayerIdentity>>,
    ) -> Result<Self, String> {
        rerelease_protocol_gate(&protocol)?;
        let layout = q2_application_layout(protocol.kind);
        let map = strip_map_path(map_path);
        let mut core = Q2GuestHostCore::new(
            world,
            scene,
            cvars,
            geometry,
            max_clients,
            map.clone(),
            Q2GuestDialect::Rerelease,
        );
        core.register_server_variables(&protocol.version.to_string());
        let checksum = block_checksum(map_bytes).to_string();
        let max_clients_text = max_clients.to_string();
        let air = core.cvars.variable_string("sv_airaccelerate");
        core.world.set_configstring(layout.map_checksum, &checksum);
        core.world
            .set_configstring(layout.max_clients, &max_clients_text);
        core.world.set_configstring(layout.air_accelerate, &air);
        let transcoder = RereleaseNativeTranscoder::new(protocol)?;
        Ok(Self {
            core,
            numeric,
            protocol,
            layout,
            gamedir: gamedir_last_segment(content_dir),
            transcoder,
            downloads,
            identity,
            messages: Vec::new(),
            local_messages: Vec::new(),
            progressed_messages: Vec::new(),
            local_recipients: HashSet::new(),
        })
    }

    pub fn protocol(&self) -> Q2ChannelProtocol {
        self.protocol
    }

    pub fn layout(&self) -> Q2ApplicationLayout {
        self.layout
    }

    pub fn max_clients(&self) -> usize {
        self.core.max_clients
    }

    pub fn core(&self) -> &Q2GuestHostCore<W, S> {
        &self.core
    }

    pub fn core_mut(&mut self) -> &mut Q2GuestHostCore<W, S> {
        &mut self.core
    }

    pub fn downloads(&self) -> &dyn Q2ApplicationDownloads {
        &*self.downloads
    }

    fn native_state(
        &self,
        player: &Q2ApplicationPlayer,
    ) -> Result<ContractQ2RereleasePlayer, String> {
        self.core.require_player(player)?;
        Ok(self.core.world.player_state(player.source_entity))
    }

    fn view_origin(&self, player: &Q2ApplicationPlayer) -> Result<Vec3, String> {
        let state = self.native_state(player)?;
        Ok(rerelease_view_origin(&self.numeric, &state))
    }

    fn player_messages(
        &self,
        player: &Q2ApplicationPlayer,
        incoming: &[WireMessage],
    ) -> Result<Vec<WireMessage>, String> {
        self.core.require_player(player)?;
        let mut out = Vec::new();
        for message in incoming {
            let audience = classic_audience(&message.source.audience);
            if self.core.audience_includes(player, audience)? {
                out.push(WireMessage {
                    source: message.source.clone(),
                    wire: message.wire.clone(),
                });
            }
        }
        Ok(out)
    }

    fn collect_messages(&mut self) -> Result<Vec<WireMessage>, String> {
        let mut out = Vec::new();
        for source in self.core.world.raw_messages() {
            let wire_bytes = self.transcoder.transcode(&source.bytes)?;
            let mut wire = source.clone();
            wire.bytes = wire_bytes;
            out.push(WireMessage { source, wire });
        }
        Ok(out)
    }

    /// `admit`: wire-edition match, KEX seat suffix, social identity gate.
    pub fn admit(
        &mut self,
        from: &NetworkAddress,
        request: &RereleaseAdmissionRequest,
        request_protocol: &Q2ChannelProtocol,
        session: &mut dyn Q2GuestSession,
    ) -> Result<RereleaseAdmission, Q2GameCallbackError> {
        q2_game_callback(|| -> Result<RereleaseAdmission, String> {
            if request_protocol.kind != self.protocol.kind
                || request_protocol.version != self.protocol.version
            {
                return Ok(RereleaseAdmission::Rejected {
                    reason: "Native game and requested wire editions differ".to_string(),
                });
            }
            let Some(slot) = self.core.free_slot() else {
                return Ok(RereleaseAdmission::Rejected {
                    reason: "Server is full".to_string(),
                });
            };
            let loopback = matches!(from, NetworkAddress::Loopback { .. });
            let client = session.create_client(slot, loopback);
            let mut info = q2_userinfo(&request.userinfo);
            if request_protocol.kind == Q2ChannelProtocolKind::Kex {
                fold_kex_seat_suffix(&mut info, request.split_seat);
            }
            set_userinfo(&mut info, "ip", address_key(from, true));
            let social_id = request.social_ids.first().cloned().unwrap_or_default();
            if !social_id.is_empty() && self.identity.is_none() {
                session.close_client(&client);
                return Ok(RereleaseAdmission::Rejected {
                    reason: "Server has no rerelease social identity owner".to_string(),
                });
            }
            if let Some(identity) = self.identity.as_mut() {
                if let Err(error) =
                    identity.bind(&client, request.split_seat.unwrap_or(0), &social_id)
                {
                    identity.unbind(&client);
                    session.close_client(&client);
                    return Err(error);
                }
            }
            let joined = join_userinfo(&info);
            let result = match self
                .core
                .world
                .connect(slot + 1, &joined, &social_id, false)
            {
                Ok(result) => result,
                Err(error) => {
                    if let Some(identity) = self.identity.as_mut() {
                        identity.unbind(&client);
                    }
                    session.close_client(&client);
                    return Err(error);
                }
            };
            if !result.allowed {
                if let Some(identity) = self.identity.as_mut() {
                    identity.unbind(&client);
                }
                session.close_client(&client);
                let reason = userinfo_get(&q2_userinfo(&result.userinfo), "rejmsg")
                    .unwrap_or("Connection refused")
                    .to_string();
                return Ok(RereleaseAdmission::Rejected { reason });
            }
            let actor = session.register_native_client(&client);
            let player = Q2ApplicationPlayer {
                client,
                actor,
                source_entity: slot + 1,
            };
            self.core.register_player(player.clone());
            Ok(RereleaseAdmission::Accepted { player })
        })
    }

    /// `disconnect` with the social-identity unbind step.
    pub fn disconnect(
        &mut self,
        player: &Q2ApplicationPlayer,
        session: &mut dyn Q2GuestSession,
    ) -> Result<(), Q2GameCallbackError> {
        q2_game_callback(|| {
            self.core.require_player(player)?;
            let client = player.client.clone();
            if let Some(identity) = self.identity.as_mut() {
                identity.unbind(&client);
            }
            let session_ref = std::cell::RefCell::new(session);
            let sim_disconnect =
                |actor: &ActorId| session_ref.borrow_mut().disconnect_simulation(actor);
            let close_client = |client: &ClientId| {
                session_ref.borrow_mut().close_client(client);
                Ok(())
            };
            self.core
                .disconnect(player, sim_disconnect, close_client, None)?;
            Ok(())
        })
    }

    /// `gameState` (rerelease `serverFps` from frame milliseconds).
    pub fn game_state(&self, player: &Q2ApplicationPlayer) -> Result<Q2GuestGameState, String> {
        self.core.require_player(player)?;
        let configs = self.core.world.configstrings();
        let mut baselines: BTreeMap<i32, Q2EntityState> = BTreeMap::new();
        for state in self.core.world.entity_states() {
            if state.classic.model_indexes.iter().any(|index| *index != 0)
                || state.classic.sound != 0
                || state.effects_u64 != 0
            {
                baselines.insert(state.classic.number as i32, from_q2_entity(&state.classic));
            }
        }
        let level_name = configs
            .get(&0)
            .cloned()
            .unwrap_or_else(|| self.core.map.clone());
        let frame_ms = self.core.world.frame_milliseconds();
        Ok(Q2GuestGameState {
            server_count: 1,
            attract_loop: false,
            gamedir: self.gamedir.clone(),
            client_number: player.source_entity - 1,
            level_name,
            server_state: 2,
            server_fps: 1000.0 / frame_ms,
            config_strings: configs,
            baselines,
        })
    }

    /// `frame`: rerelease visibility (beam/shadow/sound PHs), `sv_novis`
    /// and `1024` server-flag bypass, sound attenuation cutoff.
    pub fn frame(
        &self,
        player: &Q2ApplicationPlayer,
        server_frame: i32,
    ) -> Result<Q2GuestFrame, String> {
        self.core.require_player(player)?;
        let origin = self.view_origin(player)?;
        let leaf = self.core.scene.point_leaf(origin);
        let area = self.core.scene.leaf_area(leaf);
        let clusters = neighbor_clusters(&self.core.scene, origin, &self.numeric);
        let novis = self.core.cvars.variable_value("sv_novis") != 0.0;
        let mut entities: Vec<Q2EntityState> = Vec::new();
        for state in self.core.world.entity_states() {
            let classic = &state.classic;
            let has_model = classic.model_indexes.iter().any(|index| *index != 0);
            if !has_model && state.effects_u64 == 0 && classic.sound == 0 && classic.event == 0 {
                continue;
            }
            let info = self.core.world.entity_info(classic.number as i32);
            let visible: bool;
            if classic.number as i32 == player.source_entity
                || (info.server_flags & 1024) != 0
                || novis
            {
                visible = true;
            } else if !self.core.scene.areas_connected(area, info.areas[0])
                && !self.core.scene.areas_connected(area, info.areas[1])
            {
                continue;
            } else {
                let visible_kind = |kind: Q2GuestVisibilityScope| -> Result<bool, String> {
                    match &info.clusters {
                        None => self.core.headnode_visible(info.headnode, &clusters, kind),
                        Some(targets) => Ok(targets.iter().any(|target| {
                            clusters
                                .iter()
                                .any(|from| self.core.scene.cluster_visible(*from, *target, kind))
                        })),
                    }
                };
                let beam = (classic.render_effects & 128) != 0;
                let shadow = (classic.render_effects & 16384) != 0;
                let scope = if beam || shadow || classic.sound != 0 {
                    Q2GuestVisibilityScope::Phs
                } else {
                    Q2GuestVisibilityScope::Pvs
                };
                if !visible_kind(scope)? {
                    continue;
                }
                let distance = numeric_distance(
                    &self.numeric,
                    origin,
                    Vec3 {
                        x: classic.origin[0],
                        y: classic.origin[1],
                        z: classic.origin[2],
                    },
                );
                if classic.sound != 0 {
                    let (attenuation, silent) = sound_attenuation(state.loop_attenuation);
                    if !silent
                        && self
                            .numeric
                            .multiply(self.numeric.subtract(distance, 80.0), attenuation)
                            > 1.0
                    {
                        visible = has_model && (beam || visible_kind(Q2GuestVisibilityScope::Pvs)?);
                    } else {
                        visible = true;
                    }
                } else {
                    visible = has_model || shadow || distance <= 400.0;
                }
            }
            if !visible {
                continue;
            }
            let mut wire = from_q2_entity(classic);
            if info.owner_slot == Some(player.source_entity) {
                wire.solid = 0;
            }
            entities.push(wire);
        }
        let player_wire = from_q2_rerelease_player(&self.native_state(player)?)?;
        Ok(Q2GuestFrame {
            server_frame,
            delta_frame: -1,
            suppressed_count: 0,
            area_bits: self.core.scene.area_bits(area),
            player: player_wire,
            entities,
        })
    }

    /// `observe`: air-accelerate sync + transcoded message buffers.
    pub fn observe(&mut self) -> Result<(), String> {
        let air = self.core.cvars.variable_string("sv_airaccelerate");
        if self
            .core
            .world
            .configstrings()
            .get(&self.layout.air_accelerate)
            != Some(&air)
        {
            self.core
                .world
                .set_configstring(self.layout.air_accelerate, &air);
        }
        self.local_recipients.clear();
        self.local_messages = self.collect_messages()?;
        let mut messages: Vec<WireMessage> = self
            .progressed_messages
            .iter()
            .map(|message| WireMessage {
                source: message.source.clone(),
                wire: message.wire.clone(),
            })
            .collect();
        messages.extend(self.local_messages.iter().map(|message| WireMessage {
            source: message.source.clone(),
            wire: message.wire.clone(),
        }));
        self.messages = messages;
        self.progressed_messages.clear();
        Ok(())
    }

    /// `observeProgress`: buffer transcoded messages.
    pub fn observe_progress(&mut self) -> Result<(), String> {
        self.local_recipients.clear();
        self.local_messages = self.collect_messages()?;
        self.progressed_messages
            .extend(self.local_messages.iter().map(|message| WireMessage {
                source: message.source.clone(),
                wire: message.wire.clone(),
            }));
        Ok(())
    }

    /// `localMessages`: source records for this recipient.
    pub fn local_messages(
        &mut self,
        player: &Q2ApplicationPlayer,
    ) -> Result<Vec<RereleaseGuestMessage>, String> {
        self.core.require_player(player)?;
        if self.local_recipients.contains(&player.client.slot()) {
            return Ok(Vec::new());
        }
        self.local_recipients.insert(player.client.slot());
        Ok(self
            .player_messages(player, &self.local_messages)?
            .into_iter()
            .map(|message| message.source)
            .collect())
    }

    pub fn note_local_delivered(&mut self, player: &Q2ApplicationPlayer) {
        self.local_recipients.insert(player.client.slot());
    }

    /// `rawMessages`: transcoded wire records.
    pub fn raw_messages(
        &self,
        player: &Q2ApplicationPlayer,
    ) -> Result<Vec<RereleaseGuestMessage>, String> {
        Ok(self
            .player_messages(player, &self.messages)?
            .into_iter()
            .map(|message| message.wire)
            .collect())
    }

    /// `sourceMessages`: untranscoded source records.
    pub fn source_messages(
        &self,
        player: &Q2ApplicationPlayer,
    ) -> Result<Vec<RereleaseGuestMessage>, String> {
        Ok(self
            .player_messages(player, &self.messages)?
            .into_iter()
            .map(|message| message.source)
            .collect())
    }

    /// `events`: no rerelease guest events.
    pub fn events(&self) -> Vec<Q2ServerEvent> {
        Vec::new()
    }

    /// `input`: rerelease wire user command (KEX carries `serverFrame`).
    pub fn input(
        &mut self,
        player: &Q2ApplicationPlayer,
        wire: &Usercmd,
        sequence: u32,
        session: &mut dyn Q2GuestSession,
    ) -> Result<(), Q2GameCallbackError> {
        q2_game_callback(|| {
            self.core.require_player(player)?;
            let frame = if self.protocol.kind == Q2ChannelProtocolKind::Kex {
                wire.server_frame
            } else {
                sequence as i32
            };
            let command = to_q2_rerelease_command(wire, frame);
            session.observe_rerelease(&player.actor, &player.client, sequence, &command);
            self.core.world.think(player.source_entity, &command);
            Ok(())
        })
    }

    /// `expandClientCommand`: `$cvar` expansion over the host cvars.
    pub fn expand_client_command(
        &mut self,
        text: &str,
        print: &mut dyn FnMut(String),
    ) -> Option<String> {
        let cvars = &self.core.cvars;
        expand_command_macros(
            text,
            |name| cvars.variable_string(name),
            print,
            CommandTextMode::Source,
        )
    }

    /// `supportsSourceWire` host leg (shared surface).
    pub fn supports_source_wire(
        &self,
        readiness: crate::q2_guest_host::Q2GuestSourceWireReadiness,
    ) -> crate::q2_guest_host::Q2GuestSourceWireSupport {
        self.core.supports_source_wire(readiness)
    }

    /// `discovery.status` host leg.
    pub fn discovery_status(&self) -> crate::q2_guest_host::Q2GuestDiscoveryStatus {
        self.core.discovery_status()
    }

    /// `discovery.info` host leg.
    pub fn discovery_info(&self) -> crate::q2_guest_host::Q2GuestDiscoveryInfo {
        self.core.discovery_info()
    }

    /// `carriedPlayer` host leg: re-registers a carried client/actor.
    pub fn carried_player(&mut self, client: ClientId, actor: ActorId) -> Q2ApplicationPlayer {
        self.core.carried_player(client, actor)
    }

    /// `begin` host leg.
    pub fn begin(&mut self, player: &Q2ApplicationPlayer) -> Result<(), String> {
        self.core.begin(player)
    }

    /// `userinfo` host leg.
    pub fn userinfo(&mut self, player: &Q2ApplicationPlayer, value: &str) -> Result<(), String> {
        self.core.userinfo(player, value)
    }

    /// `command` host leg (tokenized `commandText` core).
    pub fn command(
        &mut self,
        player: &Q2ApplicationPlayer,
        name: &str,
        args: &[String],
    ) -> Result<(), String> {
        self.core.command(player, name, args)
    }

    /// `commandText` host leg.
    pub fn command_text(&mut self, player: &Q2ApplicationPlayer, text: &str) -> Result<(), String> {
        self.core.command_text(player, text)
    }
}

// ---------------------------------------------------------------------------
// Host live-leg helpers shared by both editions.
// ---------------------------------------------------------------------------

/// `messageOptions` host leg (`Q2ApplicationServerHost.messageOptions`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Q2GuestMessageOptions {
    pub max_config_strings: usize,
    pub inventory_slots: usize,
    pub max_clients: usize,
}

pub fn classic_message_options(max_clients: usize) -> Q2GuestMessageOptions {
    Q2GuestMessageOptions {
        max_config_strings: 2080,
        inventory_slots: 256,
        max_clients,
    }
}

pub fn rerelease_message_options(max_clients: usize) -> Q2GuestMessageOptions {
    Q2GuestMessageOptions {
        max_config_strings: 12448,
        inventory_slots: 256,
        max_clients,
    }
}

/// Classic `frame(milliseconds)` cadence gate: only 100ms (the source
/// `RunFrame` cadence) is valid.
pub fn classic_frame_cadence_ok(milliseconds: f64) -> Result<(), String> {
    if milliseconds != 100.0 {
        return Err("API 3 RunFrame requires the source 100ms cadence".to_string());
    }
    Ok(())
}

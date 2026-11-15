// SPDX-License-Identifier: GPL-2.0-or-later
//! Session contracts.
//! Port of `src/contracts/session.ts` (checkpoints, snapshots,
//! simulation seams) plus the event types in that file and
//! `NetworkEvent` in `src/contracts/protocol.ts`.
//!
//! The Q1/Q2/Q3 presentation-event types below are owned by their
//! content modules; they live here because `SimulationPresentation`
//! unions them.

use crate::content::{CharacterSelection, ExecutableRecipe, ProviderReference};
use crate::execution::GuestCheckpoint;
use crate::gameplay::{ArsenalIntent, CombatState, DamageOutcome, InventoryEntry, TransitionDecision};
use crate::identity::{ActorId, CallbackId, ClientId, ProviderId, SeatId, SessionId};
use crate::math::Vec3;
use crate::numeric::RandomState;
use crate::protocol::UserCommand;
use crate::time::{FrameContext, SourceTime, ThinkBoundary};

/// Saved actor handle (slot + generation).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedActorId {
    pub slot: u32,
    pub generation: u32,
}

/// `CommandSource` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum CommandSource {
    LocalSeat { seat: SeatId, client: ClientId },
    RemoteClient { client: ClientId },
    Bot { provider: crate::identity::ProviderId },
}

/// `ActorCommand.angleSpace` in `src/contracts/session.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorCommandAngleSpace {
    Absolute,
    SourceRelative,
}

/// `ActorCommand` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorCommand {
    pub actor: ActorId,
    pub source: CommandSource,
    pub sequence: f64,
    pub angle_space: Option<ActorCommandAngleSpace>,
    pub command: UserCommand,
    pub arsenal: Option<ArsenalIntent>,
}

/// `ModClientCommand` (mod-client session command).
#[derive(Clone, Debug, PartialEq)]
pub struct ModClientCommand {
    pub input: ActorCommand,
    pub time: SourceTime,
}

/// `EventAudience` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum EventAudience {
    World,
    Seat { seat: SeatId },
    Client { client: ClientId },
}

/// `NetworkEvent` in `src/contracts/protocol.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NetworkEvent {
    Print { level: i32, text: String },
    CenterPrint { text: String },
    CommandText { text: String },
    ConfigString { index: i32, value: String },
    Sound {
        entity_number: i32,
        channel: i32,
        sound_index: i32,
        origin: Option<Vec3>,
        volume: f64,
        attenuation: f64,
        delay_seconds: f64,
    },
    Q1Damage { armor: f64, blood: f64, source: Vec3 },
    Q1Particle { origin: Vec3, direction: Vec3, count: i64, color: i64 },
    Q2Layout { program: String },
    Q2Inventory { counts: Vec<f64> },
    Q2MuzzleFlash { entity_number: i32, flash: i32, monster: bool },
    Q3ServerCommand { sequence: i64, text: String },
    Disconnect { reason: String },
}

/// `SimulationEventPayload` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SimulationEventPayload {
    Sound {
        resource: String,
        actor: Option<ActorId>,
        origin: Vec3,
        channel: f64,
        volume: f64,
        attenuation: f64,
    },
    Damage { outcome: DamageOutcome },
    Transition { decision: TransitionDecision },
    Message { event: NetworkEvent, source_presentation_sequence: Option<i64> },
}

/// `SimulationEvent` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationEvent {
    pub sequence: i64,
    pub time: SourceTime,
    pub audience: EventAudience,
    pub payload: SimulationEventPayload,
}

/// `Q1SoundChannel` in `src/content/q1/foundation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1SoundChannel {
    Auto,
    Weapon,
    Voice,
    Item,
    Body,
    Slot(i64),
}

/// `Q1BeamStyle` in `src/content/q1/foundation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1BeamStyle {
    Lightning1,
    Lightning2,
    Lightning3,
    Grapple,
}

/// `Q1Effect` — effect choice in the `effect` variant of `Q1Event`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Effect {
    Blood,
    Gunshot,
    Spike,
    Superspike,
    Explosion,
    Teleport,
    Muzzleflash,
    Pickup,
    LavaSplash,
    TarExplosion,
    MeatSpray,
    WizardSpike,
    KnightSpike,
}

/// `Q1Weapon` in `src/content/q1/foundation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Weapon {
    Axe,
    Shotgun,
    Supershotgun,
    Nailgun,
    Supernailgun,
    Grenadelauncher,
    Rocketlauncher,
    Lightning,
    HipnoticLaser,
    HipnoticMjolnir,
    HipnoticProximity,
    RogueLavaNailgun,
    RogueLavaSupernailgun,
    RogueMultiGrenade,
    RogueMultiRocket,
    RoguePlasma,
    RogueGrapple,
    Mg3Laser,
    Mg3Mjolnir,
    CtfGrapple,
}

/// `Q1Powerup` in `src/content/q1/foundation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Powerup {
    Quad,
    Invulnerability,
    Invisibility,
    Suit,
    HipnoticWetsuit,
    HipnoticEmpathy,
    RogueShield,
    RogueAntigrav,
    Mg3Lavasuit,
    Q3Haste,
    Q3Regen,
    Q3Flight,
}

/// `Q1CharacterAttack` in `src/content/q1/foundation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1CharacterAttack {
    Axe { variant: i64 },
    Shotgun,
    Rocket,
    Nail,
    Lightning,
}

/// `Q1MessageArg` — `(string | number)` in `Q1MessagePart.args`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1MessageArg {
    Text(String),
    Number(f64),
}

/// `Q1MessagePart` in `src/content/q1/foundation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1MessagePart {
    pub text: String,
    pub args: Option<Vec<Q1MessageArg>>,
}

/// `Q1Event` in `src/content/q1/foundation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1Event {
    StopSound { actor: ActorId, channel: f64 },
    Sound { origin: Option<Vec3>, actor: ActorId, path: String, channel: Q1SoundChannel, attenuation: f64, volume: f64 },
    Ambient { origin: Vec3, path: String, volume: f64, attenuation: f64 },
    Message { player: ActorId, text: String, center: bool, args: Option<Vec<Q1MessageArg>>, parts: Option<Vec<Q1MessagePart>> },
    Effect { effect: Q1Effect, actor: Option<ActorId>, origin: Vec3, amount: f64, muzzle: Option<(Vec3, Vec3)> },
    ColoredExplosion { origin: Vec3, color_start: f64, color_length: f64 },
    StaticModel { path: String, frame: f64, color_map: f64, skin: f64, origin: Vec3, angles: Vec3 },
    Particles { origin: Vec3, direction: Vec3, color: f64, count: f64 },
    ServerCommand { text: String },
    Camera { player: ActorId, origin: Vec3, angles: Vec3, view_offset: Option<Vec3> },
    Beam { style: Q1BeamStyle, actor: ActorId, start: Vec3, end: Vec3 },
    Lightstyle { style: f64, pattern: String },
    MonsterTotal { total: f64 },
    Secret { actor: ActorId, total: f64, found: f64 },
    MonsterKilled { actor: ActorId, total: f64, found: f64 },
    Weapon { player: ActorId, weapon: Q1Weapon, view_model: String, frame: f64, punch: f64, attack: Option<Q1CharacterAttack> },
    TeleportPlayer { player: ActorId, angles: Vec3, lock_until: f64 },
    Powerup { player: ActorId, powerup: Q1Powerup, expires: f64 },
    Intermission { origin: Vec3, angles: Vec3, map: String, exit_after: f64, track: f64 },
    Finale { text: String, stage: i64 },
    Achievement { player: Option<ActorId>, id: String },
}

/// `Q2PlayerEvent` in `src/content/q2/base/player/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PlayerEvent {
    Print { target: Option<ActorId>, level: String, text: String },
    Userinfo { actor: ActorId, slot: i64, name: String, skin: String },
    Stufftext { actor: ActorId, text: String },
    View { actor: ActorId, view: crate::player::Q2PlayerView },
    Scoreboard { actor: ActorId, rows: Vec<crate::player::Q2ScoreRow>, killer: Option<ActorId>, reliable: bool },
    Inventory { actor: ActorId, entries: Vec<crate::gameplay::InventoryEntry>, visible: Option<bool>, selected: Option<String>, labels: Vec<(String, String)> },
    Help { actor: ActorId, visible: bool },
    LoadMenu { actor: ActorId },
    Trail { actor: ActorId, origin: Vec3, time: f64 },
    Chase { actor: ActorId, target: Option<ActorId> },
}

/// `ContentId` in `src/contracts/content.ts`.
pub type ContentId = String;

/// `Q1Fog` in `src/materials/legacy-fog.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1Fog {
    pub density: f64,
    pub color: Vec3,
}

/// `Q1FogTransition` in `src/materials/legacy-fog.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogTransition {
    pub previous: Q1Fog,
    pub target: Q1Fog,
    pub start: f64,
    pub duration: f64,
}

/// `Q1ClientMetadataEvent` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ClientMetadataEventKind {
    Name,
    Social,
    PlayerInfo,
    Colors,
    Frags,
    Ping,
}

/// `Q1ClientMetadataEvent` — value is a string for the first three
/// kinds, an integer for the rest.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1ClientMetadataValue {
    Text(String),
    Integer(i64),
}

/// `Q1ClientMetadataEvent` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClientMetadataEvent {
    pub kind: Q1ClientMetadataEventKind,
    pub slot: i64,
    pub value: Q1ClientMetadataValue,
}

/// `Q1SessionEvent` — `{ kind: "level-completed" | "back-to-lobby" }`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1SessionEvent {
    LevelCompleted,
    BackToLobby,
}

/// `MusicEvent` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum MusicEvent {
    CdTrack { track: f64 },
    Pause { paused: bool },
}

/// `Q1SourceFinale` in `src/content/q1/base/rules.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1SourceFinale {
    Finale { text: String, track: f64 },
    SellScreen,
}

/// `Q1IntermissionResult` in `src/content/q1/base/rules.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1IntermissionResult {
    Waiting,
    Travel { map: String },
    Finale { text: String, track: f64 },
    SellScreen,
}

/// `Q1SkyEvent` — `{ kind: "skybox"; name }`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SkyEvent {
    pub name: String,
}

/// `Q1FogEvent` — `{ kind: "transition"; player; transition; skyFactor }`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1FogEvent {
    pub player: Option<ActorId>,
    pub transition: Q1FogTransition,
    pub sky_factor: f64,
}

/// `ViewResetReason` — `"spawn" | "teleport" | "freeze" | "source"`.
#[derive(Clone, Debug, PartialEq)]
pub enum ViewResetReason {
    Spawn,
    Teleport,
    Freeze,
    Source,
}

/// `PresentationOwnerEvent` — `{ kind: "retired" | "refreshed"; owner }`.
#[derive(Clone, Debug, PartialEq)]
pub enum PresentationOwnerEvent {
    Retired { owner: crate::presentation::PresentationOwner },
    Refreshed { owner: crate::presentation::PresentationOwner },
}

/// `DebugGraphEvent` — `{ kind: "sample"; value; color }`.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugGraphEvent {
    pub value: f64,
    pub color: i64,
}

/// `ModuleRecord` — `ModuleIdentity` value in
/// `src/persistence/execution.ts` (contracts-owned copy).
#[derive(Clone, Debug, PartialEq)]
pub struct ModuleRecord {
    pub id: String,
    pub artifact_path: String,
    pub digest: String,
    pub revision: String,
}

/// `QvmAbiProfile` choice in a Q3 source player event.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3AbiProfile {
    Modern,
    LegacyBase,
}

/// `Q3Sequence` in a Q3 source player event.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3Sequence {
    External { time: i64 },
    Predictable { sequence: i64 },
}

/// `Q3SourceEntityState` — flat `EntityState` record in
/// `src/network/q3/state/entity.ts` as carried by the codec.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceEntityState {
    pub number: f64,
    pub e_type: f64,
    pub e_flags: f64,
    pub pos: Q3Trajectory,
    pub apos: Q3Trajectory,
    pub time: f64,
    pub time2: f64,
    pub origin: Vec3,
    pub origin2: Vec3,
    pub angles: Vec3,
    pub angles2: Vec3,
    pub other_entity_num: f64,
    pub other_entity_num2: f64,
    pub ground_entity_num: f64,
    pub constant_light: f64,
    pub loop_sound: f64,
    pub modelindex: f64,
    pub modelindex2: f64,
    pub client_num: f64,
    pub frame: f64,
    pub solid: f64,
    pub event: f64,
    pub event_parm: f64,
    pub powerups: f64,
    pub weapon: f64,
    pub legs_anim: f64,
    pub torso_anim: f64,
    pub generic1: f64,
}

/// `Q3Trajectory` — `Trajectory<number>` in
/// `src/network/q3/state/trajectory.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3Trajectory {
    pub trajectory_type: f64,
    pub time: f64,
    pub duration: f64,
    pub base: Vec3,
    pub delta: Vec3,
}

/// `Q3SourceEvent` in `src/app/bootstrap/simulation/q3/host.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q3SourceEvent {
    Print { text: String },
    Log { text: String },
    ServerCommand { client: f64, text: String },
    ConsoleCommand { execution: String, text: String },
    DropClient { client: f64, reason: String },
    Configstring { index: f64, value: String },
    Sound { actor: ActorId, origin: Vec3, velocity: Vec3, path: String, channel: i64, volume: f64, loop_: bool },
    PlayerEvent {
        actor: ActorId,
        module: ModuleRecord,
        abi_profile: Q3AbiProfile,
        player_state: crate::protocol::Q3PlayerState,
        event: i64,
        parameter: i64,
        sequence: Q3Sequence,
        origin: Vec3,
        time: f64,
    },
    EntityEvent { actor: ActorId, state: Q3SourceEntityState, origin: Vec3, time: f64 },
}

/// `Q2PresentationSoundLoop` — `"start" | "stop" | "once"`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PresentationSoundLoop {
    Start,
    Stop,
    Once,
}

/// `Q2LightCone` — nullable value in `dynamic-light.cone`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2LightCone {
    pub direction: Vec3,
    pub cos_half_angle: f64,
}

/// `Q2PresentationEvent` in `src/content/q2/foundation/host.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PresentationEvent {
    Model { actor: ActorId, path: String, attached_models: Vec<String>, frame: f64, old_frame: f64, scale: f64, alpha: f64, skin: f64, effects: f64, render_flags: f64 },
    Visibility { actor: ActorId, visible: bool },
    Sound { actor: Option<ActorId>, origin: Vec3, path: String, channel: f64, volume: f64, attenuation: f64, reliable: bool, loop_: Q2PresentationSoundLoop, loop_owner: Option<String>, local: Option<bool> },
    Centerprint { actor: ActorId, text: String, instant: Option<bool>, duration_seconds: Option<f64> },
    Print { actor: Option<ActorId>, level: String, text: String },
    Help { slot: i64, text: String },
    Lightstyle { style: f64, pattern: String },
    Music { track: String },
    Effect { effect: String, origin: Vec3, direction: Vec3, count: f64, color: f64 },
    DamageIndicator { actor: ActorId, origin: Vec3, amount: f64 },
    Pickup { player: ActorId, item: String, icon: String, name: String },
    Poi { origin: Vec3, message: String, fields: Vec<(String, String)> },
    DynamicLight { actor: ActorId, origin: Vec3, color: Vec3, visible: bool, radius: f64, intensity: f64, resolution: f64, fade_start: f64, fade_end: f64, lightstyle: f64, cone: Option<Q2LightCone> },
    Beam { actor: ActorId, start: Vec3, end: Vec3, width: f64, color: f64, visible: bool },
    MonsterBeam { effect: String, actor: ActorId, start: Vec3, end: Vec3 },
    MonsterMuzzleflash { actor: ActorId, flash: f64, origin: Vec3, direction: Vec3 },
    EntityEvent { actor: ActorId, event: f64 },
}

/// `Q2WeaponEvent` in `src/content/q2/foundation/weapons/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2WeaponEvent {
    Muzzleflash { actor: ActorId, flash: f64, silenced: bool },
    Beam { effect: String, actor: Option<ActorId>, start: Vec3, end: Vec3, duration: f64 },
    ViewWeapon { actor: ActorId, weapon: Option<String>, model: String, player_model: f64, frame: f64, skin: f64, rate: f64, kick_origin: Vec3, kick_angles: Vec3 },
    PlayerAnimation { actor: ActorId, priority: String, first: f64, last: f64, reset_time: bool },
    InvisibilityReveal { actor: ActorId, until: f64 },
}

/// `DebugLine` — `{ kind: "sample" }` shape used by debug-shapes.
#[derive(Clone, Debug, PartialEq)]
pub struct DebugLine {
    pub start: Vec3,
    pub end: Vec3,
    pub color: crate::math::Vec4,
    pub depth_test: bool,
}

/// `WorldTextOrientation`.
#[derive(Clone, Debug, PartialEq)]
pub enum WorldTextOrientation {
    Billboard,
    Fixed { angles: Vec3 },
}

/// `WorldTextInput`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldTextInput {
    pub text: String,
    pub origin: Vec3,
    pub color: crate::math::Vec4,
    pub cell_size: f64,
    pub distance_cull_factor: Option<f64>,
    pub orientation: WorldTextOrientation,
    pub depth_test: bool,
    pub font: String,
}

/// `Q2Fog` in `src/content/q2/rerelease/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Fog {
    pub density: f64,
    pub color: Vec3,
    pub sky_factor: f64,
}

/// `Q2HeightFog`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2HeightFog {
    pub start_color: Vec3,
    pub start_distance: f64,
    pub end_color: Vec3,
    pub end_distance: f64,
    pub falloff: f64,
    pub density: f64,
}

/// `Q2FogState`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2FogState {
    pub fog: Q2Fog,
    pub height_fog: Q2HeightFog,
}

/// `Q2RereleaseLevelEntry`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseLevelEntry {
    pub map: String,
    pub name: String,
    pub visit_order: f64,
    pub total_secrets: f64,
    pub found_secrets: f64,
    pub total_monsters: f64,
    pub killed_monsters: f64,
    pub time: f64,
}

/// `Q2RereleaseEvent` in `src/content/q2/rerelease/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2RereleaseEvent {
    DebugShapes { lines: Vec<DebugLine>, lifetime_milliseconds: f64 },
    WorldText { text: WorldTextInput, lifetime: f64 },
    LocalizedPrint { actor: Option<ActorId>, level: String, text: String, args: Vec<String> },
    MissionObjective { actor: ActorId, text: String, args: Vec<String>, talk_sound: bool },
    MissionStatus { actor: ActorId, icon_visible: bool },
    ScreenBlend { actor: ActorId, blend: crate::math::Vec4 },
    HelpComputer { actor: ActorId, visible: bool, primary: String, secondary: String, slow_time: bool },
    Fog { actor: ActorId, value: Q2FogState, transition_milliseconds: f64 },
    Flashlight { actor: ActorId, enabled: bool, hand: String },
    Poi { actor: ActorId, position: Vec3, image: String, duration: f64, color: f64 },
    RemovePoi { actor: ActorId, key: f64 },
    KeyedPoi { actor: ActorId, key: f64, position: Vec3, image: String, duration: f64, color: f64, flags: f64 },
    DirectionalDamage { actor: ActorId, direction: Vec3, damage: f64, health: bool, armor: bool, shield: bool },
    HelpPath { actor: ActorId, first: bool, position: Vec3, direction: Vec3 },
    CoopRespawn { actor: ActorId, state: String, lives: f64 },
    Autosave,
    Alpha { actor: ActorId, alpha: f64 },
    EndOfUnit { levels: Vec<Q2RereleaseLevelEntry>, button_time: f64 },
    PlayerDogtag { actor: ActorId, value: String },
    DynamicLight { actor: ActorId, origin: Vec3, radius: f64, color: Vec3, visible: bool },
    RestartLevel { map: String },
    Story { text: String },
    Achievement { id: String },
    Sky { name: String, rotation: f64, auto_rotate: bool, axis: Vec3 },
    Healthbar { actor: ActorId, slot: f64, target: ActorId, name: String, fraction: f64, visible: bool },
    ItemVisibility { actor: ActorId, item: ActorId, visible: bool },
}

/// `Q1AddonEvent` in `src/content/q1/addons/context.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1AddonEvent {
    Music { track: f64, loop_track: f64 },
    SellScreen,
    Alpha { actor: ActorId, alpha: f64 },
    RuneCollected { player: ActorId, bits: f64, program: String },
    Cutscene { camera: Vec3, angles: Vec3 },
    Fog { player: Option<ActorId>, density: f64, color: Vec3, sky_factor: f64, duration: f64 },
    PunchAngle { player: ActorId, angles: Vec3 },
    ViewRoll { player: ActorId, roll: f64 },
    Lightning { actor: ActorId, style: i64, start: Vec3, end: Vec3 },
    ColoredExplosion { origin: Vec3, color_start: f64, color_length: f64 },
    MonsterCount { count: f64 },
    DeveloperMessage { text: String },
    ActorEffects { actor: ActorId, effects: f64 },
    DebugBounds { min: Vec3, max: Vec3, color: f64, lifetime: f64, depth_test: bool },
}

/// `Q1ClientSnapshot` — `client` payload of a Q1 composition client event.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1ClientSnapshot {
    pub actor: ActorId,
    pub slot: f64,
    pub name: String,
    pub frags: f64,
    pub shirt: f64,
    pub pants: f64,
    pub team: f64,
    pub observer: bool,
    pub no_target: bool,
    pub userinfo: Vec<(String, String)>,
}

/// `CtfStatus` — `{ red; blue; flags; runeItems }`.
#[derive(Clone, Debug, PartialEq)]
pub struct CtfStatus {
    pub red: f64,
    pub blue: f64,
    pub flags: f64,
    pub rune_items: f64,
}

/// `Q1CompositionEvent` in `src/content/composition/q1/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1CompositionEvent {
    Addon { event: Q1AddonEvent },
    Client { client: Q1ClientSnapshot },
    ClientLeft { actor: ActorId, slot: f64 },
    CtfStatus { actor: ActorId, status: CtfStatus },
    CtfCapture { team: String, total: f64 },
    Prompt { actor: ActorId, title: String, choices: Vec<(String, f64)> },
    ClearPrompt { actor: ActorId },
    SourceLog { actor: ActorId, action: String },
    DeveloperMessage { text: String },
    LevelPresentation { event: Q1SourceFinale },
}

/// `Q2CtfScoreRow` — `{ slot; name; score; ping; carriedFlag }`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfScoreRow {
    pub slot: f64,
    pub name: String,
    pub score: f64,
    pub ping: f64,
    pub carried_flag: Option<i64>,
}

/// `Q2CtfAdminSettings`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CtfAdminSettings {
    pub match_minutes: f64,
    pub setup_minutes: f64,
    pub start_seconds: f64,
    pub weapons_stay: bool,
    pub instant_items: bool,
    pub quad_drop: bool,
    pub instant_weapons: bool,
    pub match_lock: bool,
}

/// `Q2CtfEvent`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2CtfEvent {
    Scoreboard { actor: ActorId, red: Vec<Q2CtfScoreRow>, blue: Vec<Q2CtfScoreRow>, spectators: Vec<Q2CtfScoreRow>, captures: (f64, f64), totals: (f64, f64), layout: String },
    Hud { actor: ActorId, captures: (f64, f64), flag_states: (String, String), team: i64, carried_flag: Option<i64>, tech: Option<String>, id_target: Option<ActorId>, blink_team: Option<i64>, match_: String },
    Menu { actor: ActorId, title: String, entries: Vec<(String, Option<String>)> },
    MatchStatus { text: String },
    AdminSettings { actor: ActorId, settings: Q2CtfAdminSettings },
    GrappleCable { actor: ActorId, start: Vec3, end: Vec3, offset: Vec3 },
}

/// `LmctfScoreRow` — `{ actor; slot; name; team; score; ping }`.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfScoreRow {
    pub actor: ActorId,
    pub slot: f64,
    pub name: String,
    pub team: i64,
    pub score: f64,
    pub ping: f64,
}

/// `LmctfEvent`.
#[derive(Clone, Debug, PartialEq)]
pub enum LmctfEvent {
    GrappleCable { actor: ActorId, start: Vec3, end: Vec3, offset: Vec3 },
    Menu { actor: ActorId, title: String, entries: Vec<(String, Option<String>)> },
    Scoreboard { actor: ActorId, rows: Vec<LmctfScoreRow>, layout: String },
    Hud { actor: ActorId, team: i64, carried_flag: bool, rune: Option<String>, layout: String },
    ScoreLog { actor: ActorId, victim: Option<ActorId>, name: String, amount: f64, seconds: f64 },
}

/// `Q2MissionPackPlayerEffect`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2MissionPackPlayerEffect {
    TrackerPain { actor: ActorId, until: f64 },
    NukeBlind { actor: ActorId, until: f64 },
    Ir { actor: ActorId, until: f64 },
    SphereCamera { actor: ActorId, sphere: Option<ActorId>, origin: Vec3, angles: Vec3 },
}

/// `Q2MissionPackEntityEvent`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2MissionPackEntityEvent {
    Steam { id: f64, origin: Vec3, direction: Vec3, count: f64, color: f64, speed: f64, milliseconds: f64 },
    ForceWall { start: Vec3, end: Vec3, color: f64 },
}

/// `Q2CompositionEvent` in `src/content/composition/q2/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2CompositionEvent {
    Ctf { event: Q2CtfEvent },
    Lmctf { event: LmctfEvent },
    GrapplePrediction { actor: ActorId, suppressed: bool },
    Kick { actor: ActorId },
    MissionpackPlayer { event: Q2MissionPackPlayerEffect },
    MissionpackEntity { event: Q2MissionPackEntityEvent },
}

/// `SimulationPresentationEvent` in
/// `src/app/bootstrap/simulation/types.ts`, restricted to the kinds
/// whose event payloads are ported.
#[derive(Clone, Debug, PartialEq)]
pub enum SimulationPresentationEvent {
    Q1 { event: Q1Event },
    Q1Fog { event: Q1FogEvent },
    Q1Sky { event: Q1SkyEvent },
    Q1Client { event: Q1ClientMetadataEvent },
    Q1Session { event: Q1SessionEvent },
    Music { event: MusicEvent },
    Q1Level { event: Q1IntermissionResult },
    ViewReset { reason: ViewResetReason, actor: ActorId, angles: Vec3 },
    PresentationOwner { event: PresentationOwnerEvent },
    DebugGraph { event: DebugGraphEvent, recipient: Option<ActorId> },
    Q1Composition { event: Q1CompositionEvent },
    Q2 { event: Q2PresentationEvent },
    Q2Weapon { event: Q2WeaponEvent },
    Q2Composition { event: Q2CompositionEvent },
    Q2Rerelease { event: Q2RereleaseEvent },
    Q2Player { event: Q2PlayerEvent },
    Q3Character { event: Q3CharacterEvent },
    Q3Source { event: Q3SourceEvent },
}

/// `SimulationPresentationEvent` envelope fields.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationPresentation {
    pub sequence: i64,
    pub content: ContentId,
    pub seconds: f64,
    pub owner: Option<crate::presentation::PresentationOwner>,
    pub recipient: Option<ActorId>,
    pub source_entity: Option<Option<f64>>,
    pub event: SimulationPresentationEvent,
}

/// `Q3CharacterEvent` in `src/content/q3/foundation/character.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterEvent {
    pub actor: ActorId,
    pub sequence: i64,
    pub time_milliseconds: f64,
    pub event: i64,
    pub parameter: i64,
}

// ---------------------------------------------------------------------------
// Checkpoints, snapshots, and simulation seams from
// `src/contracts/session.ts`.

/// `ActorConfiguration` in `src/contracts/session.ts` ("Each actor
/// can replace these recipe defaults independently.").
#[derive(Clone, Debug, PartialEq)]
pub struct ActorConfiguration {
    pub actor: ActorId,
    pub movement: ProviderReference,
    pub character: CharacterSelection,
    pub weapons: Vec<ProviderReference>,
    pub inventory: ProviderReference,
}

impl ActorConfiguration {
    /// Take the recipe defaults for one actor (`ActorConfiguration`
    /// in `src/contracts/session.ts`). The inventory default is
    /// supplied by the caller: the contracts-crate
    /// [`ExecutableRecipe`] subset does not carry it.
    pub fn with_actor(
        actor: ActorId,
        recipe: &ExecutableRecipe,
        inventory: ProviderReference,
    ) -> ActorConfiguration {
        ActorConfiguration {
            actor,
            movement: recipe.movement.clone(),
            character: recipe.character.clone(),
            weapons: recipe.weapons.clone(),
            inventory,
        }
    }
}

/// `InputBatch` in `src/contracts/session.ts` ("Host elapsed time;
/// the simulation advances its own source clocks and frame phases.").
#[derive(Clone, Debug, PartialEq)]
pub struct InputBatch {
    pub elapsed_milliseconds: f64,
    pub commands: Vec<ActorCommand>,
}

/// `BodySnapshot` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BodySnapshot {
    pub actor: ActorId,
    pub body: crate::world::BodyState,
}

/// `InventorySnapshot` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct InventorySnapshot {
    pub actor: ActorId,
    pub entries: Vec<InventoryEntry>,
}

/// `WorldSnapshot` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorldSnapshot {
    pub session: SessionId,
    pub frame: FrameContext,
    pub actors: Vec<crate::world::ActorObservation>,
    pub bodies: Vec<BodySnapshot>,
    pub inventories: Vec<InventorySnapshot>,
    pub configurations: Vec<ActorConfiguration>,
    pub scene: crate::scene::SceneSnapshot,
}

/// `SimulationProgress` in `src/contracts/session.ts` ("Completed
/// source ticks within one input batch. Events belong to this
/// publication; the final output carries only its remaining
/// events.").
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationProgress {
    pub output: SimulationOutput,
    pub elapsed_milliseconds: f64,
    pub pending_milliseconds: f64,
}

/// `SimulationOutput` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationOutput {
    pub snapshot: WorldSnapshot,
    pub events: Vec<SimulationEvent>,
}

/// `ActorSlotCheckpoint` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorSlotCheckpoint {
    pub slot: u32,
    pub generation: u32,
    pub lifetime: ActorSlotLifetime,
}

/// `ActorSlotCheckpoint.lifetime` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum ActorSlotLifetime {
    Active { owner: ProviderId, definition: String },
    Free { freed_at: Option<SourceTime> },
}

/// `SavedBodyState` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedBodyState {
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub bounds: crate::math::Bounds,
    pub ground: Option<SavedActorId>,
}

/// `SavedBodyAttachment` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedBodyAttachment {
    pub anchor: SavedActorId,
    pub follow: crate::world::BodyAttachmentFollow,
}

/// `BodyCheckpoint` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct BodyCheckpoint {
    pub actor: SavedActorId,
    pub body: SavedBodyState,
    pub attachment: Option<SavedBodyAttachment>,
    pub link_count: i64,
    /// Spatial state may intentionally precede current field writes.
    pub linked: Option<LinkedBodyCheckpoint>,
}

/// `BodyCheckpoint.linked` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkedBodyCheckpoint {
    pub state: SavedBodyState,
    pub absolute_bounds: crate::math::Bounds,
}

/// `CombatCheckpoint` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct CombatCheckpoint {
    pub actor: SavedActorId,
    pub state: CombatState,
}

/// `InventoryCheckpoint` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryCheckpoint {
    pub actor: SavedActorId,
    pub entries: Vec<InventoryEntry>,
}

/// `ActorConfigurationCheckpoint` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ActorConfigurationCheckpoint {
    pub actor: SavedActorId,
    pub movement: ProviderReference,
    pub character: CharacterSelection,
    pub weapons: Vec<ProviderReference>,
    pub inventory: ProviderReference,
}

/// `ThinkCheckpoint` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ThinkCheckpoint {
    pub execution_provider: Option<ProviderId>,
    pub actor: SavedActorId,
    pub callback: CallbackId,
    pub due: SourceTime,
    pub boundary: ThinkBoundary,
    pub provider: ProviderId,
    pub sequence: i64,
}

/// `ProviderCheckpoint` in `src/contracts/session.ts`
/// ("Source-private state uses its provider's versioned codec,
/// including mission and match state.").
#[derive(Clone, Debug, PartialEq)]
pub struct ProviderCheckpoint {
    pub provider: ProviderId,
    pub schema: String,
    pub version: i64,
    pub bytes: Vec<u8>,
}

impl ProviderCheckpoint {
    /// The `Omit<ProviderCheckpoint, "bytes">` row used by
    /// `ModIdentity.providers` (`src/contracts/mods.ts`).
    pub fn without_bytes(&self) -> crate::mods::ProviderCheckpointRow {
        crate::mods::ProviderCheckpointRow {
            provider: self.provider.clone(),
            schema: self.schema.clone(),
            version: self.version,
        }
    }
}

/// `SelectionConsumptionEntry` in `src/contracts/session.ts` ("What
/// a running native-guest session actually did with one selection
/// axis. `honored` took full effect, `partial` took effect for some
/// of the axis and `guest-native` left the guest's own
/// implementation in charge. It is metadata for status and saves;
/// restore never reads it back as state.").
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionConsumptionEntry {
    pub axis: SelectionAxis,
    pub requested: String,
    pub outcome: SelectionOutcome,
    pub detail: String,
}

/// `SelectionConsumptionEntry.axis` in `src/contracts/session.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionAxis {
    Enemies,
    Movement,
    Character,
}

impl SelectionAxis {
    pub fn name(self) -> &'static str {
        match self {
            SelectionAxis::Enemies => "enemies",
            SelectionAxis::Movement => "movement",
            SelectionAxis::Character => "character",
        }
    }

    pub fn from_name(name: &str) -> Option<SelectionAxis> {
        match name {
            "enemies" => Some(SelectionAxis::Enemies),
            "movement" => Some(SelectionAxis::Movement),
            "character" => Some(SelectionAxis::Character),
            _ => None,
        }
    }
}

/// `SelectionConsumptionEntry.outcome` in `src/contracts/session.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionOutcome {
    Honored,
    Partial,
    GuestNative,
}

impl SelectionOutcome {
    pub fn name(self) -> &'static str {
        match self {
            SelectionOutcome::Honored => "honored",
            SelectionOutcome::Partial => "partial",
            SelectionOutcome::GuestNative => "guest-native",
        }
    }

    pub fn from_name(name: &str) -> Option<SelectionOutcome> {
        match name {
            "honored" => Some(SelectionOutcome::Honored),
            "partial" => Some(SelectionOutcome::Partial),
            "guest-native" => Some(SelectionOutcome::GuestNative),
            _ => None,
        }
    }
}

/// One `SaveImage.clocks` row in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveImageClock {
    pub provider: ProviderId,
    pub time: SourceTime,
}

/// One `SaveImage.random` row in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveImageRandom {
    pub provider: ProviderId,
    pub state: RandomState,
}

/// `SaveImage` in `src/contracts/session.ts`.
#[derive(Clone, Debug)]
pub struct SaveImage {
    /// Empty when nothing was narrowed; saves from before schema 4
    /// migrate to empty.
    pub consumption: Vec<SelectionConsumptionEntry>,
    pub mods: Option<crate::mods::ModSessionCheckpoint>,
    pub schema_version: i64,
    /// Version 2 armor placeholders still need source-owner
    /// normalization during restore.
    pub legacy_armor_layout: bool,
    pub recipe: ExecutableRecipe,
    pub frame: FrameContext,
    pub next_event_sequence: i64,
    pub clocks: Vec<SaveImageClock>,
    pub random: Vec<SaveImageRandom>,
    pub actors: Vec<ActorSlotCheckpoint>,
    pub bodies: Vec<BodyCheckpoint>,
    pub combat: Vec<CombatCheckpoint>,
    pub inventories: Vec<InventoryCheckpoint>,
    pub configurations: Vec<ActorConfigurationCheckpoint>,
    pub thinks: Vec<ThinkCheckpoint>,
    pub providers: Vec<ProviderCheckpoint>,
    pub guests: Vec<GuestCheckpoint>,
}

/// `Simulation` in `src/contracts/session.ts` ("Dedicated hosts
/// construct this interface without an SDL device or a render
/// backend.").
pub trait Simulation {
    fn session(&self) -> &SessionId;
    fn recipe(&self) -> &ExecutableRecipe;
    fn step(&mut self, input: &InputBatch) -> SimulationOutput;
    fn checkpoint(&self) -> SaveImage;
    fn close(&mut self);
}

/// `SeatActorBinding` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum SeatActorBinding {
    Spectator,
    Player { actor: ActorId },
}

/// `SeatClientState` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SeatClientState {
    pub seat: SeatId,
    pub client: ClientId,
    pub actor: SeatActorBinding,
    pub ui: crate::ui::SeatUiState,
    pub presentation: crate::ui::SeatPresentationBinding,
}

/// `SeatPresentation` in `src/contracts/session.ts` ("A seat
/// receives its own event stream and constructs its own view before
/// backend submission.").
pub trait SeatPresentation {
    fn state(&self) -> &SeatClientState;
    fn receive(&mut self, events: &[SimulationEvent]);
    fn frame(&self, snapshot: &WorldSnapshot) -> crate::render::RenderFrame;
    fn render(&mut self, frame: &crate::render::RenderFrame, backend: &mut dyn crate::render::RendererBackend);
}

#[cfg(test)]
mod checkpoint_shape_tests {
    use super::*;
    use crate::identity::create_identity_owner;

    #[test]
    fn selection_names_roundtrip() {
        for name in ["enemies", "movement", "character"] {
            assert_eq!(SelectionAxis::from_name(name).unwrap().name(), name);
        }
        for name in ["honored", "partial", "guest-native"] {
            assert_eq!(SelectionOutcome::from_name(name).unwrap().name(), name);
        }
        assert_eq!(SelectionAxis::from_name("bad"), None);
        assert_eq!(SelectionOutcome::from_name("bad"), None);
    }

    #[test]
    fn provider_checkpoint_without_bytes() {
        let checkpoint = ProviderCheckpoint {
            provider: "p".to_string(),
            schema: "world:state".to_string(),
            version: 2,
            bytes: vec![1, 2, 3],
        };
        let row = checkpoint.without_bytes();
        assert_eq!(row.provider, "p");
        assert_eq!(row.version, 2);
    }

    #[test]
    fn input_batch_shape() {
        let owner = create_identity_owner("session-test");
        let batch = InputBatch { elapsed_milliseconds: 16.0, commands: vec![] };
        assert!(batch.commands.is_empty());
        let _ = owner.session();
    }

    #[test]
    fn seat_binding_variants() {
        assert!(matches!(SeatActorBinding::Spectator, SeatActorBinding::Spectator));
        let owner = create_identity_owner("session-test2");
        let player = SeatActorBinding::Player { actor: owner.actor(1, 0) };
        assert!(matches!(player, SeatActorBinding::Player { .. }));
    }

    #[test]
    fn slot_lifetime_variants() {
        let active = ActorSlotLifetime::Active { owner: "p".to_string(), definition: "d".to_string() };
        assert!(matches!(active, ActorSlotLifetime::Active { .. }));
        let free = ActorSlotLifetime::Free { freed_at: None };
        assert!(matches!(free, ActorSlotLifetime::Free { freed_at: None }));
    }

    #[test]
    fn body_checkpoint_shape() {
        let checkpoint = BodyCheckpoint {
            actor: SavedActorId { slot: 1, generation: 0 },
            body: SavedBodyState {
                origin: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                angles: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                velocity: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                bounds: crate::math::Bounds {
                    min: Vec3 { x: 0.0, y: 0.0, z: 0.0 },
                    max: Vec3 { x: 1.0, y: 1.0, z: 1.0 },
                },
                ground: None,
            },
            attachment: None,
            link_count: 1,
            linked: None,
        };
        assert_eq!(checkpoint.actor.slot, 1);
        assert!(checkpoint.attachment.is_none());
    }
}

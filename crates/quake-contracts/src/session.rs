// SPDX-License-Identifier: GPL-2.0-or-later
//! Session contracts.
//! Port of `src/contracts/session.ts` (checkpoints, snapshots,
//! simulation seams) plus the event types in that file and
//! `NetworkEvent` in `src/contracts/protocol.ts`.
//!
//! The Q1/Q2/Q3 presentation-event types below are owned by their
//! content modules; they live here because `SimulationPresentation`
//! unions them.

use std::collections::HashMap;

use crate::common::{CommandContext, CommandDialect, CommandOrigin};
use crate::content::{
    CharacterSelection, ExecutableRecipe, GameFamily, ProviderReference, ResolvedResourceReference,
};
use crate::execution::GuestCheckpoint;
use crate::flare::SceneFlare;
use crate::gameplay::{
    ActivePowerupTimer, ArmorState, ArsenalIntent, CombatState, DamageOutcome, InventoryEntry,
    ItemId, TransitionDecision, TransitionIntent,
};
use crate::held_weapon::HeldWeaponDeclaration;
use crate::identity::{ActorId, CallbackId, ClientId, ProviderId, SeatId, SessionId};
use crate::math::{Vec3, Vec4};
use crate::mods::{ModSelection, ModTravelCheckpoint};
use crate::movement::{AnimationState, ArsenalState};
use crate::numeric::RandomState;
use crate::protocol::{Q3UserCommand, UserCommand};
use crate::scene::IndexedModelSkin;
use crate::source_items::WeaponReference;
use crate::time::{FrameContext, SourceTime, ThinkBoundary};
use crate::ui::{ArsenalAmmoWarning, WeaponHudIcon, WeaponHudStatus};

/// Saved actor handle (slot + generation).
#[derive(Clone, Debug, PartialEq)]
pub struct SavedActorId {
    pub slot: u32,
    pub generation: u32,
}

/// `CommandSource` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum CommandSource {
    LocalSeat {
        seat: SeatId,
        client: ClientId,
    },
    RemoteClient {
        client: ClientId,
    },
    Bot {
        provider: crate::identity::ProviderId,
    },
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
    Print {
        level: i32,
        text: String,
    },
    CenterPrint {
        text: String,
    },
    CommandText {
        text: String,
    },
    ConfigString {
        index: i32,
        value: String,
    },
    Sound {
        entity_number: i32,
        channel: i32,
        sound_index: i32,
        origin: Option<Vec3>,
        volume: f64,
        attenuation: f64,
        delay_seconds: f64,
    },
    Q1Damage {
        armor: f64,
        blood: f64,
        source: Vec3,
    },
    Q1Particle {
        origin: Vec3,
        direction: Vec3,
        count: i64,
        color: i64,
    },
    Q2Layout {
        program: String,
    },
    Q2Inventory {
        counts: Vec<f64>,
    },
    Q2MuzzleFlash {
        entity_number: i32,
        flash: i32,
        monster: bool,
    },
    Q3ServerCommand {
        sequence: i64,
        text: String,
    },
    Disconnect {
        reason: String,
    },
}

/// `SimulationEventPayload` in `src/contracts/session.ts`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum SimulationEventPayload {
    Sound {
        resource: String,
        actor: Option<ActorId>,
        origin: Vec3,
        channel: f64,
        volume: f64,
        attenuation: f64,
    },
    Damage {
        outcome: DamageOutcome,
    },
    Transition {
        decision: TransitionDecision,
    },
    Message {
        event: NetworkEvent,
        source_presentation_sequence: Option<i64>,
    },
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
    StopSound {
        actor: ActorId,
        channel: f64,
    },
    Sound {
        origin: Option<Vec3>,
        actor: ActorId,
        path: String,
        channel: Q1SoundChannel,
        attenuation: f64,
        volume: f64,
    },
    Ambient {
        origin: Vec3,
        path: String,
        volume: f64,
        attenuation: f64,
    },
    Message {
        player: ActorId,
        text: String,
        center: bool,
        args: Option<Vec<Q1MessageArg>>,
        parts: Option<Vec<Q1MessagePart>>,
    },
    Effect {
        effect: Q1Effect,
        actor: Option<ActorId>,
        origin: Vec3,
        amount: f64,
        muzzle: Option<(Vec3, Vec3)>,
    },
    ColoredExplosion {
        origin: Vec3,
        color_start: f64,
        color_length: f64,
    },
    StaticModel {
        path: String,
        frame: f64,
        color_map: f64,
        skin: f64,
        origin: Vec3,
        angles: Vec3,
    },
    Particles {
        origin: Vec3,
        direction: Vec3,
        color: f64,
        count: f64,
    },
    ServerCommand {
        text: String,
    },
    Camera {
        player: ActorId,
        origin: Vec3,
        angles: Vec3,
        view_offset: Option<Vec3>,
    },
    Beam {
        style: Q1BeamStyle,
        actor: ActorId,
        start: Vec3,
        end: Vec3,
    },
    Lightstyle {
        style: f64,
        pattern: String,
    },
    MonsterTotal {
        total: f64,
    },
    Secret {
        actor: ActorId,
        total: f64,
        found: f64,
    },
    MonsterKilled {
        actor: ActorId,
        total: f64,
        found: f64,
    },
    Weapon {
        player: ActorId,
        weapon: Q1Weapon,
        view_model: String,
        frame: f64,
        punch: f64,
        attack: Option<Q1CharacterAttack>,
    },
    TeleportPlayer {
        player: ActorId,
        angles: Vec3,
        lock_until: f64,
    },
    Powerup {
        player: ActorId,
        powerup: Q1Powerup,
        expires: f64,
    },
    Intermission {
        origin: Vec3,
        angles: Vec3,
        map: String,
        exit_after: f64,
        track: f64,
    },
    Finale {
        text: String,
        stage: i64,
    },
    Achievement {
        player: Option<ActorId>,
        id: String,
    },
}

/// `Q2PlayerEvent` in `src/content/q2/base/player/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2PlayerEvent {
    Print {
        target: Option<ActorId>,
        level: String,
        text: String,
    },
    Userinfo {
        actor: ActorId,
        slot: i64,
        name: String,
        skin: String,
    },
    Stufftext {
        actor: ActorId,
        text: String,
    },
    View {
        actor: ActorId,
        view: crate::player::Q2PlayerView,
    },
    Scoreboard {
        actor: ActorId,
        rows: Vec<crate::player::Q2ScoreRow>,
        killer: Option<ActorId>,
        reliable: bool,
    },
    Inventory {
        actor: ActorId,
        entries: Vec<crate::gameplay::InventoryEntry>,
        visible: Option<bool>,
        selected: Option<String>,
        labels: Vec<(String, String)>,
    },
    Help {
        actor: ActorId,
        visible: bool,
    },
    LoadMenu {
        actor: ActorId,
    },
    Trail {
        actor: ActorId,
        origin: Vec3,
        time: f64,
    },
    Chase {
        actor: ActorId,
        target: Option<ActorId>,
    },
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
    Retired {
        owner: crate::presentation::PresentationOwner,
    },
    Refreshed {
        owner: crate::presentation::PresentationOwner,
    },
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
    Print {
        text: String,
    },
    Log {
        text: String,
    },
    ServerCommand {
        client: f64,
        text: String,
    },
    ConsoleCommand {
        execution: String,
        text: String,
    },
    DropClient {
        client: f64,
        reason: String,
    },
    Configstring {
        index: f64,
        value: String,
    },
    Sound {
        actor: ActorId,
        origin: Vec3,
        velocity: Vec3,
        path: String,
        channel: i64,
        volume: f64,
        loop_: bool,
    },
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
    EntityEvent {
        actor: ActorId,
        state: Q3SourceEntityState,
        origin: Vec3,
        time: f64,
    },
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
    Model {
        actor: ActorId,
        path: String,
        attached_models: Vec<String>,
        frame: f64,
        old_frame: f64,
        scale: f64,
        alpha: f64,
        skin: f64,
        effects: f64,
        render_flags: f64,
    },
    Visibility {
        actor: ActorId,
        visible: bool,
    },
    Sound {
        actor: Option<ActorId>,
        origin: Vec3,
        path: String,
        channel: f64,
        volume: f64,
        attenuation: f64,
        reliable: bool,
        loop_: Q2PresentationSoundLoop,
        loop_owner: Option<String>,
        local: Option<bool>,
    },
    Centerprint {
        actor: ActorId,
        text: String,
        instant: Option<bool>,
        duration_seconds: Option<f64>,
    },
    Print {
        actor: Option<ActorId>,
        level: String,
        text: String,
    },
    Help {
        slot: i64,
        text: String,
    },
    Lightstyle {
        style: f64,
        pattern: String,
    },
    Music {
        track: String,
    },
    Effect {
        effect: String,
        origin: Vec3,
        direction: Vec3,
        count: f64,
        color: f64,
    },
    DamageIndicator {
        actor: ActorId,
        origin: Vec3,
        amount: f64,
    },
    Pickup {
        player: ActorId,
        item: String,
        icon: String,
        name: String,
    },
    Poi {
        origin: Vec3,
        message: String,
        fields: Vec<(String, String)>,
    },
    DynamicLight {
        actor: ActorId,
        origin: Vec3,
        color: Vec3,
        visible: bool,
        radius: f64,
        intensity: f64,
        resolution: f64,
        fade_start: f64,
        fade_end: f64,
        lightstyle: f64,
        cone: Option<Q2LightCone>,
    },
    Beam {
        actor: ActorId,
        start: Vec3,
        end: Vec3,
        width: f64,
        color: f64,
        visible: bool,
    },
    MonsterBeam {
        effect: String,
        actor: ActorId,
        start: Vec3,
        end: Vec3,
    },
    MonsterMuzzleflash {
        actor: ActorId,
        flash: f64,
        origin: Vec3,
        direction: Vec3,
    },
    EntityEvent {
        actor: ActorId,
        event: f64,
    },
}

/// `Q2WeaponEvent` in `src/content/q2/foundation/weapons/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2WeaponEvent {
    Muzzleflash {
        actor: ActorId,
        flash: f64,
        silenced: bool,
    },
    Beam {
        effect: String,
        actor: Option<ActorId>,
        start: Vec3,
        end: Vec3,
        duration: f64,
    },
    ViewWeapon {
        actor: ActorId,
        weapon: Option<String>,
        model: String,
        player_model: f64,
        frame: f64,
        skin: f64,
        rate: f64,
        kick_origin: Vec3,
        kick_angles: Vec3,
    },
    PlayerAnimation {
        actor: ActorId,
        priority: String,
        first: f64,
        last: f64,
        reset_time: bool,
    },
    InvisibilityReveal {
        actor: ActorId,
        until: f64,
    },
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
    DebugShapes {
        lines: Vec<DebugLine>,
        lifetime_milliseconds: f64,
    },
    WorldText {
        text: WorldTextInput,
        lifetime: f64,
    },
    LocalizedPrint {
        actor: Option<ActorId>,
        level: String,
        text: String,
        args: Vec<String>,
    },
    MissionObjective {
        actor: ActorId,
        text: String,
        args: Vec<String>,
        talk_sound: bool,
    },
    MissionStatus {
        actor: ActorId,
        icon_visible: bool,
    },
    ScreenBlend {
        actor: ActorId,
        blend: crate::math::Vec4,
    },
    HelpComputer {
        actor: ActorId,
        visible: bool,
        primary: String,
        secondary: String,
        slow_time: bool,
    },
    Fog {
        actor: ActorId,
        value: Q2FogState,
        transition_milliseconds: f64,
    },
    Flashlight {
        actor: ActorId,
        enabled: bool,
        hand: String,
    },
    Poi {
        actor: ActorId,
        position: Vec3,
        image: String,
        duration: f64,
        color: f64,
    },
    RemovePoi {
        actor: ActorId,
        key: f64,
    },
    KeyedPoi {
        actor: ActorId,
        key: f64,
        position: Vec3,
        image: String,
        duration: f64,
        color: f64,
        flags: f64,
    },
    DirectionalDamage {
        actor: ActorId,
        direction: Vec3,
        damage: f64,
        health: bool,
        armor: bool,
        shield: bool,
    },
    HelpPath {
        actor: ActorId,
        first: bool,
        position: Vec3,
        direction: Vec3,
    },
    CoopRespawn {
        actor: ActorId,
        state: String,
        lives: f64,
    },
    Autosave,
    Alpha {
        actor: ActorId,
        alpha: f64,
    },
    EndOfUnit {
        levels: Vec<Q2RereleaseLevelEntry>,
        button_time: f64,
    },
    PlayerDogtag {
        actor: ActorId,
        value: String,
    },
    DynamicLight {
        actor: ActorId,
        origin: Vec3,
        radius: f64,
        color: Vec3,
        visible: bool,
    },
    RestartLevel {
        map: String,
    },
    Story {
        text: String,
    },
    Achievement {
        id: String,
    },
    Sky {
        name: String,
        rotation: f64,
        auto_rotate: bool,
        axis: Vec3,
    },
    Healthbar {
        actor: ActorId,
        slot: f64,
        target: ActorId,
        name: String,
        fraction: f64,
        visible: bool,
    },
    ItemVisibility {
        actor: ActorId,
        item: ActorId,
        visible: bool,
    },
}

/// `Q1AddonEvent` in `src/content/q1/addons/context.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q1AddonEvent {
    Music {
        track: f64,
        loop_track: f64,
    },
    SellScreen,
    Alpha {
        actor: ActorId,
        alpha: f64,
    },
    RuneCollected {
        player: ActorId,
        bits: f64,
        program: String,
    },
    Cutscene {
        camera: Vec3,
        angles: Vec3,
    },
    Fog {
        player: Option<ActorId>,
        density: f64,
        color: Vec3,
        sky_factor: f64,
        duration: f64,
    },
    PunchAngle {
        player: ActorId,
        angles: Vec3,
    },
    ViewRoll {
        player: ActorId,
        roll: f64,
    },
    Lightning {
        actor: ActorId,
        style: i64,
        start: Vec3,
        end: Vec3,
    },
    ColoredExplosion {
        origin: Vec3,
        color_start: f64,
        color_length: f64,
    },
    MonsterCount {
        count: f64,
    },
    DeveloperMessage {
        text: String,
    },
    ActorEffects {
        actor: ActorId,
        effects: f64,
    },
    DebugBounds {
        min: Vec3,
        max: Vec3,
        color: f64,
        lifetime: f64,
        depth_test: bool,
    },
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
    Addon {
        event: Q1AddonEvent,
    },
    Client {
        client: Q1ClientSnapshot,
    },
    ClientLeft {
        actor: ActorId,
        slot: f64,
    },
    CtfStatus {
        actor: ActorId,
        status: CtfStatus,
    },
    CtfCapture {
        team: String,
        total: f64,
    },
    Prompt {
        actor: ActorId,
        title: String,
        choices: Vec<(String, f64)>,
    },
    ClearPrompt {
        actor: ActorId,
    },
    SourceLog {
        actor: ActorId,
        action: String,
    },
    DeveloperMessage {
        text: String,
    },
    LevelPresentation {
        event: Q1SourceFinale,
    },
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
    Scoreboard {
        actor: ActorId,
        red: Vec<Q2CtfScoreRow>,
        blue: Vec<Q2CtfScoreRow>,
        spectators: Vec<Q2CtfScoreRow>,
        captures: (f64, f64),
        totals: (f64, f64),
        layout: String,
    },
    Hud {
        actor: ActorId,
        captures: (f64, f64),
        flag_states: (String, String),
        team: i64,
        carried_flag: Option<i64>,
        tech: Option<String>,
        id_target: Option<ActorId>,
        blink_team: Option<i64>,
        match_: String,
    },
    Menu {
        actor: ActorId,
        title: String,
        entries: Vec<(String, Option<String>)>,
    },
    MatchStatus {
        text: String,
    },
    AdminSettings {
        actor: ActorId,
        settings: Q2CtfAdminSettings,
    },
    GrappleCable {
        actor: ActorId,
        start: Vec3,
        end: Vec3,
        offset: Vec3,
    },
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
    GrappleCable {
        actor: ActorId,
        start: Vec3,
        end: Vec3,
        offset: Vec3,
    },
    Menu {
        actor: ActorId,
        title: String,
        entries: Vec<(String, Option<String>)>,
    },
    Scoreboard {
        actor: ActorId,
        rows: Vec<LmctfScoreRow>,
        layout: String,
    },
    Hud {
        actor: ActorId,
        team: i64,
        carried_flag: bool,
        rune: Option<String>,
        layout: String,
    },
    ScoreLog {
        actor: ActorId,
        victim: Option<ActorId>,
        name: String,
        amount: f64,
        seconds: f64,
    },
}

/// `Q2MissionPackPlayerEffect`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2MissionPackPlayerEffect {
    TrackerPain {
        actor: ActorId,
        until: f64,
    },
    NukeBlind {
        actor: ActorId,
        until: f64,
    },
    Ir {
        actor: ActorId,
        until: f64,
    },
    SphereCamera {
        actor: ActorId,
        sphere: Option<ActorId>,
        origin: Vec3,
        angles: Vec3,
    },
}

/// `Q2MissionPackEntityEvent`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2MissionPackEntityEvent {
    Steam {
        id: f64,
        origin: Vec3,
        direction: Vec3,
        count: f64,
        color: f64,
        speed: f64,
        milliseconds: f64,
    },
    ForceWall {
        start: Vec3,
        end: Vec3,
        color: f64,
    },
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
#[allow(clippy::large_enum_variant)]
pub enum SimulationPresentationEvent {
    Q1 {
        event: Q1Event,
    },
    Q1Fog {
        event: Q1FogEvent,
    },
    Q1Sky {
        event: Q1SkyEvent,
    },
    Q1Client {
        event: Q1ClientMetadataEvent,
    },
    Q1Session {
        event: Q1SessionEvent,
    },
    Music {
        event: MusicEvent,
    },
    Q1Level {
        event: Q1IntermissionResult,
    },
    ViewReset {
        reason: ViewResetReason,
        actor: ActorId,
        angles: Vec3,
    },
    PresentationOwner {
        event: PresentationOwnerEvent,
    },
    DebugGraph {
        event: DebugGraphEvent,
        recipient: Option<ActorId>,
    },
    Q1Composition {
        event: Q1CompositionEvent,
    },
    Q2 {
        event: Q2PresentationEvent,
    },
    Q2Weapon {
        event: Q2WeaponEvent,
    },
    Q2Composition {
        event: Q2CompositionEvent,
    },
    Q2Rerelease {
        event: Q2RereleaseEvent,
    },
    Q2Player {
        event: Q2PlayerEvent,
    },
    Q3Character {
        event: Q3CharacterEvent,
    },
    Q3Source {
        event: Q3SourceEvent,
    },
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

/// `SourcePresentationEvent` in `src/app/bootstrap/simulation/types.ts`:
/// the discriminated inner union that `SimulationPresentationEvent`
/// intersects with the envelope fields (carried by
/// [`SimulationPresentation`] above).
pub type SourcePresentationEvent = SimulationPresentationEvent;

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
    Active {
        owner: ProviderId,
        definition: String,
    },
    Free {
        freed_at: Option<SourceTime>,
    },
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
    fn render(
        &mut self,
        frame: &crate::render::RenderFrame,
        backend: &mut dyn crate::render::RendererBackend,
    );
}

// ---------------------------------------------------------------------------
// Simulation presentation and player types from
// `src/app/bootstrap/simulation/types.ts`.

/// `PlayerView.pitchDrift` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PitchDrift {
    pub grounded: bool,
    pub ideal_pitch: f64,
    pub disabled: bool,
}

/// `PlayerView` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerView {
    pub client_view_offset_delta: Option<Vec3>,
    pub blend: Option<Vec4>,
    pub damage_blend: Option<Vec4>,
    pub origin: Vec3,
    pub angles: Vec3,
    pub view_height: f64,
    pub kick_angles: Option<Vec3>,
    pub field_of_view: Option<f64>,
    pub foreign_character_death: bool,
    pub pitch_drift: Option<PitchDrift>,
}

/// `PlayerUiItem.kind` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerUiItemKind {
    Weapon,
    Powerup,
}

impl PlayerUiItemKind {
    pub fn name(self) -> &'static str {
        match self {
            PlayerUiItemKind::Weapon => "weapon",
            PlayerUiItemKind::Powerup => "powerup",
        }
    }

    pub fn from_name(name: &str) -> Option<PlayerUiItemKind> {
        match name {
            "weapon" => Some(PlayerUiItemKind::Weapon),
            "powerup" => Some(PlayerUiItemKind::Powerup),
            _ => None,
        }
    }
}

/// `PlayerUiItem` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerUiItem {
    pub id: ItemId,
    pub label: String,
    pub kind: PlayerUiItemKind,
    pub source_ordinal: i64,
    pub owned: bool,
    pub has_ammo: bool,
    pub count: Option<f64>,
    pub warning_count: f64,
}

/// `NativeInventoryPresentation` in
/// `src/compat/q2/native-primary-inventory.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeInventoryPresentation {
    Weapon {
        source: ProviderReference,
        weapon: ItemId,
    },
    Ammunition {
        source: ProviderReference,
        weapon: ItemId,
    },
    Item {
        source: ProviderReference,
        icon: Option<WeaponHudIcon>,
    },
}

/// One `NativeInventoryReadout.items` row in
/// `src/compat/q2/native-primary-inventory.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeInventoryRow {
    pub item: ItemId,
    pub label: String,
    pub count: f64,
}

/// `NativeInventoryReadout` in `src/compat/q2/native-primary-inventory.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct NativeInventoryReadout {
    pub presentation: Option<NativeInventoryPresentation>,
    pub items: Vec<NativeInventoryRow>,
    pub selected: Option<ItemId>,
}

/// `PlayerUi.ammo` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerUiAmmo {
    pub item: ItemId,
    pub count: f64,
}

/// `PlayerUi` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerUi {
    pub selected_arsenal: bool,
    pub native_inventory: Option<NativeInventoryReadout>,
    pub powerups: Vec<ActivePowerupTimer>,
    pub weapon_status: Option<WeaponHudStatus>,
    pub arsenal_warning: ArsenalAmmoWarning,
    pub health: f64,
    pub armor: ArmorState,
    pub active_weapon: Option<ItemId>,
    pub ammo: Option<PlayerUiAmmo>,
    pub inventory: Vec<InventoryEntry>,
    pub items: Vec<PlayerUiItem>,
}

/// `PlayerAdmission` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerAdmission {
    pub actor: ActorId,
    pub view_height: f64,
}

/// `SaveCaptureOptions` in `src/app/bootstrap/simulation/types.ts` ("An
/// autosave is the snapshot the original writes on entering a level, not a
/// player's save.").
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SaveCaptureOptions {
    pub autosave: bool,
}

impl SaveCaptureOptions {
    pub fn new(autosave: bool) -> Self {
        Self { autosave }
    }
}

/// `WorldText` in `src/text/world.ts` (`WorldTextInput` plus `content`).
#[derive(Clone, Debug, PartialEq)]
pub struct WorldText {
    pub content: ContentId,
    pub text: String,
    pub origin: Vec3,
    pub color: Vec4,
    pub cell_size: f64,
    pub distance_cull_factor: Option<f64>,
    pub orientation: WorldTextOrientation,
    pub depth_test: bool,
    pub font: String,
}

/// `Q3CharacterView` in `src/content/q3/foundation/presentation.ts`.
/// The `animation` field carries the Q3 variant only
/// (`Extract<AnimationState, { kind: "q3" }>` in TS), and `team` is
/// `"red" | "blue" | null`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3CharacterView {
    pub actor: ActorId,
    pub origin: Vec3,
    pub angles: Vec3,
    pub velocity: Vec3,
    pub movement_direction: f64,
    pub animation: AnimationState,
    pub source_flags: f64,
    pub powerups: f64,
    pub team: Option<String>,
    pub color: Vec4,
    pub scale: Option<f64>,
    pub opacity: Option<f64>,
}

/// `QvmGrappleDefinition.presentation.viewAnchor` in
/// `src/contracts/qvm-grapple.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QvmGrappleViewAnchor {
    pub path: String,
    pub tag: String,
    pub offset: Vec3,
    pub fov_above: f64,
    pub fov_scale: f64,
}

/// `SimulationPresentation.modelBeam` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelBeam {
    pub segment_length: f64,
}

/// `SimulationPresentation.shaderBeam` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ShaderBeam {
    pub path: String,
    pub end: Vec3,
    pub width: f64,
}

/// `SimulationPresentation.modelAttachments` row in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelAttachmentRef {
    pub path: String,
    pub tag: String,
}

/// `SimulationPresentation.q3GrappleCable` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GrappleCableState {
    pub owner: ActorId,
    pub owner_origin: Vec3,
    pub owner_angles: Vec3,
    pub view_height: f64,
    pub offhand: bool,
    pub attached: bool,
    pub flight: String,
    pub pull: String,
    pub hold: String,
    pub segment_length: f64,
}

/// `SimulationPresentation.q3Weapon` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3PresentationWeapon {
    pub time_milliseconds: f64,
    pub torso_animation: f64,
    pub last_fire_milliseconds: Option<f64>,
    pub firing: bool,
    pub horizontal_speed: f64,
    pub bob_cycle: f64,
    pub weapon: f64,
}

/// `SimulationPresentation` in `src/app/bootstrap/simulation/types.ts`
/// (per-entity presentation record). Named `SimulationPresentationRecord`
/// to distinguish it from the event-envelope [`SimulationPresentation`]
/// in this file, which ports the `SimulationPresentationEvent` envelope.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationPresentationRecord {
    pub held_weapon: Option<HeldWeaponDeclaration>,
    pub native_held_weapon: bool,
    pub weapon_item: Option<ItemId>,
    pub replaces_body: bool,
    pub render_owner: Option<String>,
    pub flare: Option<SceneFlare>,
    pub actor: ActorId,
    pub content: ContentId,
    pub family: GameFamily,
    pub path: String,
    pub frame: f64,
    pub old_frame: f64,
    pub back_lerp: Option<f64>,
    pub skin: f64,
    pub skin_path: Option<Option<String>>,
    pub indexed_skin: Option<IndexedModelSkin>,
    pub player_colors: Option<PlayerColors>,
    pub effects: f64,
    pub render_flags: f64,
    pub origin: Vec3,
    pub view_origin: Option<Vec3>,
    pub view_angles: Option<Vec3>,
    pub previous_origin: Option<Vec3>,
    pub model_beam: Option<ModelBeam>,
    pub shader_beam: Option<ShaderBeam>,
    pub model_attachments: Vec<ModelAttachmentRef>,
    pub model_anchor: Option<QvmGrappleViewAnchor>,
    pub q3_grapple_cable: Option<Q3GrappleCableState>,
    pub angles: Vec3,
    pub scale: f64,
    pub alpha: Option<f64>,
    pub visible: bool,
    pub view_weapon: bool,
    pub q3_weapon: Option<Q3PresentationWeapon>,
}

/// `Q3CharacterPresentationEvent` in
/// `src/app/bootstrap/simulation/types.ts`
/// (`Omit<Q3CharacterEvent, "actor"> & { actor: ActorId }`): the
/// [`Q3CharacterEvent`] already carries that `actor`.
pub type Q3CharacterPresentationEvent = Q3CharacterEvent;

/// `DebugShapePresentationAccess` in
/// `src/app/bootstrap/simulation/types.ts`.
pub trait DebugShapePresentationAccess {
    fn lines(&self) -> Vec<DebugLine>;
    fn line_width(&self) -> f64;
}

/// `SimulationPresentationAccess` in
/// `src/app/bootstrap/simulation/types.ts`. The mod-client presentation
/// source listing (`modClientPresentationSources`) has no contracts type
/// (`ActiveModClientPresentation` is owned by the world session layer)
/// and is therefore not part of this seam.
pub trait SimulationPresentationAccess {
    fn world_text(&self) -> Vec<WorldText>;
    fn player_ui(&self, actor: &ActorId) -> PlayerUi;
    fn capture_travel(&self, spawn_point: Option<&str>) -> SimulationTravel;
    fn admit_travel(&self, client: &ClientId, travel: &SimulationTravel) -> PlayerAdmission;
    fn character_views(&self) -> Vec<Q3CharacterView>;
    fn player_command(&mut self, actor: &ActorId, name: &str, args: &[String]);
    fn take_transitions(&mut self) -> Vec<TransitionIntent>;
    fn presentations(&self) -> Vec<SimulationPresentation>;
    fn drain_presentation_events(&mut self) -> Vec<SimulationPresentationEvent>;
    fn register_resource(
        &mut self,
        content: &ContentId,
        path: &str,
        resource: &ResolvedResourceReference,
    );
    fn player_view(&self, actor: &ActorId) -> PlayerView;
    fn admit_player(&self, client: &ClientId) -> PlayerAdmission;
}

// ---------------------------------------------------------------------------
// Travel captures from `src/app/bootstrap/simulation/types.ts`.

/// One `{ name, value }` row: `CvarArchiveEntry` in
/// `src/core/cvars/index.ts`, and the anonymous `{ name, value }` rows in
/// `Q3HostSettings.cvars` and `SimulationOptions` cvar lists.
#[derive(Clone, Debug, PartialEq)]
pub struct CvarEntry {
    pub name: String,
    pub value: String,
}

/// One carried client in `Q3SourceSessionCarry` (the `kind: "q3"`
/// discriminator is the struct itself).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceSessionClient {
    pub slot: i64,
    pub session: String,
    pub userinfo: String,
}

/// `Q3SourceSessionCarry` in `src/app/bootstrap/simulation/q3/types.ts`
/// ("g_session.c's seven source fields survive maps; scores, health and
/// weapons are new-level state.").
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SourceSessionCarry {
    pub world: String,
    pub clients: Vec<Q3SourceSessionClient>,
}

/// `Q1TravelState` in `src/content/q1/base/travel.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1TravelState {
    pub health: f64,
    pub max_health: f64,
    pub armor: ArmorState,
    pub inventory: Vec<InventoryEntry>,
    pub weapon: Q1Weapon,
    pub extensions: Vec<(String, Vec<u8>)>,
}

/// `Q2PlayerCarry` in `src/content/q2/base/player/types.ts`. `weapon`
/// is `Q2WeaponName | null` (a string union in TS).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2PlayerCarry {
    pub health: f64,
    pub maximum_health: f64,
    pub armor: ArmorState,
    pub inventory: Vec<InventoryEntry>,
    pub weapon: Option<String>,
    pub selected_item: Option<ItemId>,
    pub score: f64,
    pub flags: i64,
    pub power_cubes: i64,
}

/// `QuakeCSourceTravel.kind` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCSourceTravelKind {
    Netquake,
    Quakeworld,
}

impl QuakeCSourceTravelKind {
    pub fn name(self) -> &'static str {
        match self {
            QuakeCSourceTravelKind::Netquake => "netquake",
            QuakeCSourceTravelKind::Quakeworld => "quakeworld",
        }
    }

    pub fn from_name(name: &str) -> Option<QuakeCSourceTravelKind> {
        match name {
            "netquake" => Some(QuakeCSourceTravelKind::Netquake),
            "quakeworld" => Some(QuakeCSourceTravelKind::Quakeworld),
            _ => None,
        }
    }
}

/// `QuakeCSourceTravel.clients[].role` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuakeCSourceTravelRole {
    Player,
    Spectator,
}

impl QuakeCSourceTravelRole {
    pub fn name(self) -> &'static str {
        match self {
            QuakeCSourceTravelRole::Player => "player",
            QuakeCSourceTravelRole::Spectator => "spectator",
        }
    }

    pub fn from_name(name: &str) -> Option<QuakeCSourceTravelRole> {
        match name {
            "player" => Some(QuakeCSourceTravelRole::Player),
            "spectator" => Some(QuakeCSourceTravelRole::Spectator),
            _ => None,
        }
    }
}

/// One `QuakeCSourceTravel.clients` row in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCSourceTravelClient {
    pub client: ClientId,
    pub parameters: Vec<f64>,
    pub user_info: Vec<(String, String)>,
    pub role: Option<QuakeCSourceTravelRole>,
}

/// `QuakeCSourceTravel` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct QuakeCSourceTravel {
    pub kind: QuakeCSourceTravelKind,
    pub server_flags: i64,
    pub cvars: Vec<CvarEntry>,
    pub clients: Vec<QuakeCSourceTravelClient>,
}

/// `LmctfRules` in `src/content/q2/multiplayer/lmctf/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfRules {
    pub ctf_flags: f64,
    pub ref_flags: f64,
    pub runes: f64,
    pub skin_set: f64,
    pub flag_init: bool,
    pub disabled_weapons: f64,
    pub time_limit_minutes: f64,
    pub frag_limit: f64,
    pub map_list: Vec<String>,
    pub rcon_password: String,
    pub fast_switch: bool,
    pub ref_password: String,
    pub auto_lock: bool,
    pub countdown_seconds: f64,
    pub quad_seconds: f64,
}

/// One `LmctfTravel.players` row in
/// `src/content/q2/multiplayer/lmctf/types.ts` (teams are
/// `Q2CtfTeam = 0 | 1 | 2`).
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfTravelPlayer {
    pub slot: i64,
    pub team: i64,
    pub observer_team: i64,
    pub extra_flags: i64,
}

/// `LmctfTravel` in `src/content/q2/multiplayer/lmctf/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct LmctfTravel {
    pub rules: LmctfRules,
    pub countdown: bool,
    pub paused: bool,
    pub players: Vec<LmctfTravelPlayer>,
}

/// `Q2RereleaseCampaignState.mission` in
/// `src/content/q2/rerelease/campaign.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseMission {
    pub primary: String,
    pub secondary: String,
    pub primary_changes: i64,
    pub secondary_changes: i64,
}

/// `Q2RereleaseCampaignState` in `src/content/q2/rerelease/campaign.ts`.
/// The `levels` map is carried as entries (each entry already holds
/// its map name).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2RereleaseCampaignState {
    pub cross_unit_flags: i64,
    pub visited_maps: Vec<String>,
    pub levels: Vec<Q2RereleaseLevelEntry>,
    pub mission: Q2RereleaseMission,
}

/// `SimulationTravel` q2 `landmark` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2Landmark {
    pub client_slot: i64,
    pub name: String,
    pub relative_origin: Vec3,
    pub relative_velocity: Vec3,
    pub relative_view_angles: Vec3,
}

/// `SimulationTravel.source` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum SimulationTravelSource {
    Q1 {
        flags: i64,
        skill: i64,
    },
    QuakeC(QuakeCSourceTravel),
    Q2 {
        server_flags: i64,
        lmctf: Option<LmctfTravel>,
        rerelease: Option<Q2RereleaseCampaignState>,
        landmark: Option<Q2Landmark>,
    },
    Shared,
}

/// `HandAction` in `src/content/q2/foundation/weapons/hand-action.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum HandAction {
    Idle,
    Disarmed,
    Preparing {
        frame: f64,
        next_at: f64,
        release_queued: bool,
    },
    Cooking {
        expires_at: f64,
    },
    Releasing {
        expires_at: f64,
        throw_at: f64,
    },
    Recovering {
        ready_at: f64,
        require_release: bool,
    },
}

/// `HandGrenadeLoadout` in `src/content/q2/equipment/hand-grenades.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeLoadout {
    pub enabled: bool,
    pub initial_ammo: f64,
    pub capacity: f64,
    pub infinite_ammo: bool,
}

/// `HandGrenadeEquipmentState` in
/// `src/content/q2/equipment/hand-grenades.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeEquipmentState {
    pub config: HandGrenadeLoadout,
    pub action: HandAction,
}

/// `HandGrenadeTravel` in `src/app/bootstrap/simulation/equipment-runtime.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct HandGrenadeTravel {
    pub state: HandGrenadeEquipmentState,
    pub ammo: InventoryEntry,
    pub seconds: f64,
}

/// `Q1SelectedArsenalTravel` in
/// `src/app/bootstrap/simulation/arsenal/q1.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q1SelectedArsenalTravel {
    pub weapon: Q1Weapon,
    pub inventory: Vec<InventoryEntry>,
    pub extensions: Option<Vec<(String, Vec<u8>)>>,
}

/// `Q3ArsenalRuntimeState.product` in `src/content/q3/foundation/arsenal.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ArsenalProduct {
    Baseq3,
    Missionpack,
}

impl Q3ArsenalProduct {
    pub fn name(self) -> &'static str {
        match self {
            Q3ArsenalProduct::Baseq3 => "baseq3",
            Q3ArsenalProduct::Missionpack => "missionpack",
        }
    }

    pub fn from_name(name: &str) -> Option<Q3ArsenalProduct> {
        match name {
            "baseq3" => Some(Q3ArsenalProduct::Baseq3),
            "missionpack" => Some(Q3ArsenalProduct::Missionpack),
            _ => None,
        }
    }
}

/// `Q3ExternalWeaponSlot` in `src/movement/q3/weapon.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q3ExternalWeaponSlot {
    Active,
    HolsterRequested,
    Dropping,
    Holstered,
    ResumeRequested,
}

impl Q3ExternalWeaponSlot {
    pub fn name(self) -> &'static str {
        match self {
            Q3ExternalWeaponSlot::Active => "active",
            Q3ExternalWeaponSlot::HolsterRequested => "holster-requested",
            Q3ExternalWeaponSlot::Dropping => "dropping",
            Q3ExternalWeaponSlot::Holstered => "holstered",
            Q3ExternalWeaponSlot::ResumeRequested => "resume-requested",
        }
    }

    pub fn from_name(name: &str) -> Option<Q3ExternalWeaponSlot> {
        match name {
            "active" => Some(Q3ExternalWeaponSlot::Active),
            "holster-requested" => Some(Q3ExternalWeaponSlot::HolsterRequested),
            "dropping" => Some(Q3ExternalWeaponSlot::Dropping),
            "holstered" => Some(Q3ExternalWeaponSlot::Holstered),
            "resume-requested" => Some(Q3ExternalWeaponSlot::ResumeRequested),
            _ => None,
        }
    }
}

/// `Q3ArsenalRuntimeState` in `src/content/q3/foundation/arsenal.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3ArsenalRuntimeState {
    pub product: Q3ArsenalProduct,
    pub max_health: f64,
    pub spectator: bool,
    pub persistent_powerup_tag: f64,
    pub holdable_item: f64,
    pub holdable_tag: f64,
    pub respawned: bool,
    pub use_item_held: bool,
    pub event_sequence: f64,
    pub fractional_milliseconds: f64,
    pub external_slot: Q3ExternalWeaponSlot,
    pub requested_weapon: Option<f64>,
}

/// `Q3SelectedArsenalCheckpoint` in
/// `src/app/bootstrap/simulation/arsenal/q3.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q3SelectedArsenalCheckpoint {
    pub supply_profile: Option<ItemId>,
    pub arsenal: ArsenalState,
    pub runtime: Q3ArsenalRuntimeState,
    pub torso_animation: f64,
    pub last_fire_milliseconds: Option<f64>,
    pub pending_use: Option<Option<ItemId>>,
}

/// `SimulationTravel` player `selectedArsenal` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum SelectedArsenalTravel {
    Q1(Q1SelectedArsenalTravel),
    Q2 {
        weapon: Option<ItemId>,
        inventory: Vec<InventoryEntry>,
    },
    Q3 {
        state: Q3SelectedArsenalCheckpoint,
        milliseconds: f64,
    },
}

/// `SimulationTravel` player `state` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub enum PlayerTravelState {
    Q1 {
        carry: Q1TravelState,
    },
    Q2 {
        carry: Q2PlayerCarry,
    },
    QuakeC,
    Shared {
        health: f64,
        armor: ArmorState,
        inventory: Vec<InventoryEntry>,
    },
}

/// One player row of `SimulationTravel` in
/// `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationTravelPlayer {
    pub client: ClientId,
    pub weapon_slot: Option<WeaponReference>,
    pub hand_grenades: Option<HandGrenadeTravel>,
    pub selected_arsenal: Option<SelectedArsenalTravel>,
    pub state: PlayerTravelState,
}

/// `SimulationTravel` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct SimulationTravel {
    pub spawn_point: String,
    pub source: SimulationTravelSource,
    pub players: Vec<SimulationTravelPlayer>,
}

// ---------------------------------------------------------------------------
// Simulation options from `src/app/bootstrap/simulation/types.ts`.
//
// Only data-carrying fields cross this seam. Function-typed slots
// (`prepareRereleaseNavigation`, `promptSupported`, `modFiles`, and the
// `WindowsCapabilities` clock services `weaponBehaviorRealTime` and
// `weaponBehaviorClock`) and prepared values owned by the app layer
// (`sourceRegistry`, the `q3Guest` writable/common runtime options and
// the `q2Guest` capabilities) stay with the app layer; the prepared
// handles below are carried as opaque references for traceability.

/// `SimulationOptions.mode` in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimulationMode {
    Singleplayer,
    Coop,
    Deathmatch,
}

impl SimulationMode {
    pub fn name(self) -> &'static str {
        match self {
            SimulationMode::Singleplayer => "singleplayer",
            SimulationMode::Coop => "coop",
            SimulationMode::Deathmatch => "deathmatch",
        }
    }

    pub fn from_name(name: &str) -> Option<SimulationMode> {
        match name {
            "singleplayer" => Some(SimulationMode::Singleplayer),
            "coop" => Some(SimulationMode::Coop),
            "deathmatch" => Some(SimulationMode::Deathmatch),
            _ => None,
        }
    }
}

/// `SimulationOptions.playerColors` in
/// `src/app/bootstrap/simulation/types.ts` ("Local player's Q1
/// shirt/pants colors for foreign-character presentation.").
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerColors {
    pub top: f64,
    pub bottom: f64,
}

/// One recorded `SimulationOptions.playerIdentity` binding in
/// `src/app/bootstrap/simulation/types.ts` (the callable
/// `(client) => { seat; socialId }` resolved to its per-client
/// data). `seat` is the TS number.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerIdentityRecord {
    pub client: ClientId,
    pub seat: i64,
    pub social_id: String,
}

/// `SimulationOptions.q3Guest` in `src/app/bootstrap/simulation/types.ts`
/// (the `writable`/`common` runtime options are app-owned).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3GuestOptions {
    pub prepared: String,
    pub game_directory: String,
    pub game_type: Option<i64>,
}

/// Native Q2 guest edition in `src/app/bootstrap/simulation/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeQ2GuestEdition {
    Classic,
    Rerelease,
}

/// `NativeQ2GuestCallbacks` in `src/app/bootstrap/simulation/types.ts`.
/// The `capabilities` half (`WindowsCapabilities`) is owned by the
/// app layer.
pub trait NativeQ2GuestCallbacks {
    fn print(&mut self, text: &str);
    fn add_command(&mut self, text: &str);
    fn debug_graph(&mut self, value: f64, color: i64);
}

/// `NativeQ2GuestOptions` in `src/app/bootstrap/simulation/types.ts`: the
/// edition plus the app-owned prepared-guest reference; the callback
/// half is [`NativeQ2GuestCallbacks`], and the rerelease service
/// selections (`localize`, `clipboard`, `semanticBindings`) stay with
/// the app layer.
#[derive(Clone, Debug, PartialEq)]
pub enum NativeQ2GuestOptions {
    Classic { prepared: String },
    Rerelease { prepared: String },
}

/// `SimulationOptions` in `src/app/bootstrap/simulation/types.ts`.
/// `identity` carries the `SessionId` of the TS `IdentityOwner`;
/// `world` and `mounts` carry the app-owned `ApplicationWorld` and
/// `MountedContent` references as opaque strings.
#[derive(Clone, Debug)]
pub struct SimulationOptions {
    pub identity: SessionId,
    pub recipe: ExecutableRecipe,
    pub world: String,
    pub mounts: String,
    pub skill: i64,
    pub mode: SimulationMode,
    pub seed: i64,
    pub max_clients: i64,
    pub travel: Option<SimulationTravel>,
    pub restore: Option<SaveImage>,
    pub restored_clients: Vec<ClientId>,
    pub dedicated: Option<bool>,
    pub start_items: Option<String>,
    pub player_colors: Option<PlayerColors>,
    pub initial_spawn_point: Option<String>,
    pub q2_next_server: Option<String>,
    pub q2_cvars: Vec<CvarEntry>,
    pub q3_cvars: Vec<CvarEntry>,
    pub source_archive: Vec<CvarEntry>,
    pub has_source_registry: bool,
    pub initial_source_milliseconds: Option<f64>,
    pub q3_session: Option<Q3SourceSessionCarry>,
    pub enabled_mods: Vec<ModSelection>,
    pub mod_travel: Option<ModTravelCheckpoint>,
    pub q3_guest: Option<Q3GuestOptions>,
    pub q2_guest: Option<NativeQ2GuestOptions>,
    pub original_save_candidate: bool,
    pub player_identity: Vec<PlayerIdentityRecord>,
    pub prepared_qvm_grapple: Option<String>,
    pub prepared_mods: Vec<String>,
    pub mod_commands: Option<String>,
    pub weapon_behaviors: Vec<String>,
    pub prepared_quake_c: Option<String>,
    pub native_q2_travel: Option<String>,
    pub native_import: Option<String>,
    pub server_profile: Option<String>,
    pub monster_navigation: Option<String>,
}

// ---------------------------------------------------------------------------
// Q3 source host from `src/app/bootstrap/simulation/q3/host.ts`.

/// `Q3HostSettings` in `src/app/bootstrap/simulation/q3/host.ts`.
/// `has_source_registry` carries the `sourceRegistry` presence bit whose
/// registry object itself is owned by the app layer; `source_archive`
/// is `sourceArchive` (`CvarArchiveEntry` rows).
#[derive(Clone, Debug, PartialEq)]
pub struct Q3HostSettings {
    pub game_type: i64,
    pub single_player: bool,
    pub max_clients: i64,
    pub map_name: String,
    pub has_source_registry: bool,
    pub source_archive: Vec<CvarEntry>,
    pub cvars: Vec<CvarEntry>,
}

/// Set one cvar by name, overwriting any earlier value.
fn set_cvar_entry(cvars: &mut Vec<CvarEntry>, name: &str, value: String) {
    if let Some(entry) = cvars.iter_mut().find(|entry| entry.name == name) {
        entry.value = value;
    } else {
        cvars.push(CvarEntry {
            name: name.to_string(),
            value,
        });
    }
}

impl Q3HostSettings {
    /// The host-level cvar merge from `createQ3SourceHost` in
    /// `src/app/bootstrap/simulation/q3/host.ts`, applied after the
    /// server-state map finals (`sv_mapname`, `sv_maxclients`,
    /// `mapname`) from its `Q3ServerState` constructor
    /// (`server-state.ts`): `sv_mapname`/`sv_maxclients`/`mapname`,
    /// the source archive, `g_gametype`, `ui_singlePlayerActive`,
    /// then `cvars`. The `g_gametype` default and the archive are
    /// applied only without a source registry.
    pub fn merged_cvars(&self) -> Vec<CvarEntry> {
        let mut cvars = Vec::new();
        set_cvar_entry(&mut cvars, "sv_mapname", self.map_name.clone());
        set_cvar_entry(&mut cvars, "sv_maxclients", self.max_clients.to_string());
        set_cvar_entry(&mut cvars, "mapname", self.map_name.clone());
        if !self.has_source_registry {
            for entry in &self.source_archive {
                set_cvar_entry(&mut cvars, &entry.name, entry.value.clone());
            }
            set_cvar_entry(&mut cvars, "g_gametype", self.game_type.to_string());
        }
        set_cvar_entry(
            &mut cvars,
            "ui_singlePlayerActive",
            if self.single_player {
                "1".to_string()
            } else {
                "0".to_string()
            },
        );
        for entry in &self.cvars {
            set_cvar_entry(&mut cvars, &entry.name, entry.value.clone());
        }
        cvars
    }
}

/// `Q3HostOperations` in `src/app/bootstrap/simulation/q3/host.ts`: the
/// session-side seam [`create_q3_source_host`] composes. The world and
/// movement roles of the TS type (`actors`, `bodies`, `callbacks`,
/// `combat`, `inventory`, `scene`, `moverActors`, `deathAnimations`,
/// `bots`, and the movement-host callbacks such as `schedule`,
/// `runThink`, `collision`, `armorContext`, `foreign` and
/// `spawnPlayer`) are owned by the world/app layers and do not cross
/// this seam; the host delegates them through
/// [`Q3SourceHost::operations`].
pub trait Q3HostOperations {
    fn now(&mut self) -> i64;
    fn emit(&mut self, event: Q3SourceEvent);
    fn client_number(&mut self, actor: &ActorId) -> i64;
    fn source_command(&mut self, input: &ActorCommand) -> Q3UserCommand;
}

/// Source configstring slots (`Q3_CONFIGSTRINGS` in the Q3 source:
/// `MAX_CONFIGSTRINGS`).
pub const Q3_CONFIGSTRING_COUNT: i64 = 1024;

const Q3_CONFIGSTRING_ERROR: &str = "Q3 configstring outside source range";

fn validate_configstring_index(index: i64) -> Result<(), String> {
    if !(0..Q3_CONFIGSTRING_COUNT).contains(&index) {
        return Err(Q3_CONFIGSTRING_ERROR.to_string());
    }
    Ok(())
}

/// The default `getUserinfo` value from `createQ3SourceHost` in
/// `src/app/bootstrap/simulation/q3/host.ts`.
pub fn default_q3_userinfo(client: i64) -> String {
    format!(
        r"\name\Player {}\ip\localhost\handicap\100\model\sarge/default\team_model\sarge/default",
        client + 1
    )
}

/// The default stored command from `createQ3SourceHost` in
/// `src/app/bootstrap/simulation/q3/host.ts`.
pub fn default_q3_user_command(now_milliseconds: i64) -> Q3UserCommand {
    Q3UserCommand {
        server_time_milliseconds: now_milliseconds as f64,
        angle_words: [0, 0, 0],
        buttons: 0.0,
        weapon: 2.0,
        forward_move: 0.0,
        right_move: 0.0,
        up_move: 0.0,
    }
}

/// `Q3SourceHost` returned by [`create_q3_source_host`]: engine
/// imports plus in-memory server state that publishes real
/// commands/configuration to the session event consumer.
pub struct Q3SourceHost<Ops> {
    operations: Ops,
    settings: Q3HostSettings,
    cvars: Vec<CvarEntry>,
    configstrings: HashMap<i64, String>,
    userinfos: HashMap<i64, String>,
    commands: HashMap<i64, Q3UserCommand>,
}

impl<Ops: Q3HostOperations> Q3SourceHost<Ops> {
    pub fn operations(&self) -> &Ops {
        &self.operations
    }

    pub fn operations_mut(&mut self) -> &mut Ops {
        &mut self.operations
    }

    pub fn settings(&self) -> &Q3HostSettings {
        &self.settings
    }

    /// The assembled host cvar registry (`serverState.cvars`).
    pub fn cvars(&self) -> &[CvarEntry] {
        &self.cvars
    }

    pub fn cvar(&self, name: &str) -> Option<&str> {
        self.cvars
            .iter()
            .find(|entry| entry.name == name)
            .map(|entry| entry.value.as_str())
    }

    pub fn set_cvar(&mut self, name: &str, value: &str) {
        set_cvar_entry(&mut self.cvars, name, value.to_string());
    }

    fn emit(&mut self, event: Q3SourceEvent) {
        self.operations.emit(event);
    }

    pub fn print(&mut self, text: &str) {
        self.emit(Q3SourceEvent::Print {
            text: text.to_string(),
        });
    }

    pub fn log(&mut self, text: &str) {
        self.emit(Q3SourceEvent::Log {
            text: text.to_string(),
        });
    }

    pub fn send_server_command(&mut self, client: i64, text: &str) {
        self.emit(Q3SourceEvent::ServerCommand {
            client: client as f64,
            text: text.to_string(),
        });
    }

    pub fn drop_client(&mut self, client: i64, reason: &str) {
        self.emit(Q3SourceEvent::DropClient {
            client: client as f64,
            reason: reason.to_string(),
        });
    }

    pub fn append_console_command(&mut self, text: &str) {
        self.emit(Q3SourceEvent::ConsoleCommand {
            execution: "append".to_string(),
            text: text.to_string(),
        });
    }

    pub fn execute_console_now(&mut self, text: &str) {
        self.emit(Q3SourceEvent::ConsoleCommand {
            execution: "now".to_string(),
            text: text.to_string(),
        });
    }

    /// `engine.getUserinfo`: the stored value, else the default.
    pub fn get_userinfo(&self, client: i64) -> String {
        self.userinfos
            .get(&client)
            .cloned()
            .unwrap_or_else(|| default_q3_userinfo(client))
    }

    pub fn set_userinfo(&mut self, client: i64, value: &str) {
        self.userinfos.insert(client, value.to_string());
    }

    /// `engine.getUserCommand`: the stored command, else the default
    /// stamped with `now()`.
    pub fn get_user_command(&mut self, client: i64) -> Q3UserCommand {
        if let Some(command) = self.commands.get(&client) {
            return command.clone();
        }
        let now = self.operations.now();
        default_q3_user_command(now)
    }

    pub fn set_user_command(&mut self, client: i64, command: Q3UserCommand) {
        self.commands.insert(client, command);
    }

    /// `serverState.clearClient`.
    pub fn clear_client(&mut self, client: i64) {
        self.userinfos.remove(&client);
        self.commands.remove(&client);
    }

    /// `sourceCommand`: run the operations command, then store it under
    /// the actor's client number.
    pub fn source_command(&mut self, input: &ActorCommand) -> Q3UserCommand {
        let command = self.operations.source_command(input);
        let client = self.operations.client_number(&input.actor);
        self.commands.insert(client, command.clone());
        command
    }

    /// `entityEvent`: forward to the session event consumer.
    pub fn entity_event(&mut self, event: Q3SourceEvent) {
        self.emit(event);
    }

    pub fn get_configstring(&self, index: i64) -> Result<String, String> {
        validate_configstring_index(index)?;
        Ok(self.configstrings.get(&index).cloned().unwrap_or_default())
    }

    pub fn has_configstring(&self, index: i64) -> Result<bool, String> {
        validate_configstring_index(index)?;
        Ok(self.configstrings.contains_key(&index))
    }

    /// `configstrings.set`: an unchanged value is stored silently;
    /// a changed value is stored and emitted as a configstring event.
    pub fn set_configstring(&mut self, index: i64, value: &str) -> Result<(), String> {
        validate_configstring_index(index)?;
        if self
            .configstrings
            .get(&index)
            .is_some_and(|current| current == value)
        {
            return Ok(());
        }
        self.configstrings.insert(index, value.to_string());
        self.emit(Q3SourceEvent::Configstring {
            index: index as f64,
            value: value.to_string(),
        });
        Ok(())
    }
}

/// `createQ3SourceHost` in `src/app/bootstrap/simulation/q3/host.ts`:
/// copies the operations, builds the server state from the settings,
/// then publishes real commands and configuration to the session event
/// consumer. The full `Q3ServerState` is owned by the app layer
/// (`server-state.ts`); the server-cvar definition table
/// (`q3-common-cvars.ts`) and the `configstring 0` server-info
/// refresh are outside this seam.
pub fn create_q3_source_host<Ops: Q3HostOperations>(
    operations: Ops,
    settings: Q3HostSettings,
) -> Q3SourceHost<Ops> {
    let cvars = settings.merged_cvars();
    Q3SourceHost {
        operations,
        settings,
        cvars,
        configstrings: HashMap::new(),
        userinfos: HashMap::new(),
        commands: HashMap::new(),
    }
}

// ---------------------------------------------------------------------------
// Mod operation bundle and deferred unregistration from
// `src/world/session/mods.ts` (`ModOperations`, `ModRegistrations`).
//
// Source adapters own execution; the session owner orders and
// releases their shared registrations. The executable tables
// (`ActorCallbackTable.operations`, the combat damage operation
// and the shared inventory operations) stay owned by the world
// layer; these contracts types carry the bundle shape, the
// registration identity and the deferred unregistration that
// `ModRegistrations.register` performs: stamp provider/order,
// register the contribution, defer the removal into the scope.

/// `ModOperationRegistration.kind` in
/// `src/world/gameplay/mod-composition.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModOperationKind {
    Transform,
    Observe,
    Replace,
}

impl ModOperationKind {
    pub fn name(self) -> &'static str {
        match self {
            ModOperationKind::Transform => "transform",
            ModOperationKind::Observe => "observe",
            ModOperationKind::Replace => "replace",
        }
    }

    pub fn from_name(name: &str) -> Option<ModOperationKind> {
        match name {
            "transform" => Some(ModOperationKind::Transform),
            "observe" => Some(ModOperationKind::Observe),
            "replace" => Some(ModOperationKind::Replace),
            _ => None,
        }
    }
}

/// `ModRegistrationIdentity` in `src/world/gameplay/mod-composition.ts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRegistrationIdentity {
    pub provider: ProviderId,
    /// `${string}:${string}` in TS.
    pub id: String,
    pub order: i64,
}

/// `ModContribution<Request, Result>` in `src/world/session/mods.ts`:
/// the registration without its owner stamp (`WithoutOwner`). Only
/// the registration `id` and the transform/observe/replace `kind`
/// are caller-supplied; the `provider`/`order` pair belong to the
/// owning mod and are injected by [`ModRegistrations`] at
/// registration time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModContribution {
    pub id: String,
    pub kind: ModOperationKind,
}

/// One actor callback operation (`ActorCallbackTable.operations` in
/// `src/world/actors/callbacks.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActorModOperation {
    Think,
    Touch,
    Use,
    Pain,
    Die,
}

impl ActorModOperation {
    pub fn name(self) -> &'static str {
        match self {
            ActorModOperation::Think => "actor.think",
            ActorModOperation::Touch => "actor.touch",
            ActorModOperation::Use => "actor.use",
            ActorModOperation::Pain => "actor.pain",
            ActorModOperation::Die => "actor.die",
        }
    }

    pub fn from_name(name: &str) -> Option<ActorModOperation> {
        match name {
            "actor.think" => Some(ActorModOperation::Think),
            "actor.touch" => Some(ActorModOperation::Touch),
            "actor.use" => Some(ActorModOperation::Use),
            "actor.pain" => Some(ActorModOperation::Pain),
            "actor.die" => Some(ActorModOperation::Die),
            _ => None,
        }
    }
}

/// One shared inventory operation (`SharedInventoryTable.operations`
/// in `src/world/gameplay/inventory.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InventoryModOperation {
    Give,
    Consume,
    Configure,
    AdjustSourceCounter,
}

impl InventoryModOperation {
    pub fn name(self) -> &'static str {
        match self {
            InventoryModOperation::Give => "inventory.give",
            InventoryModOperation::Consume => "inventory.consume",
            InventoryModOperation::Configure => "inventory.configure",
            InventoryModOperation::AdjustSourceCounter => "inventory.adjust-source-counter",
        }
    }

    pub fn from_name(name: &str) -> Option<InventoryModOperation> {
        match name {
            "inventory.give" => Some(InventoryModOperation::Give),
            "inventory.consume" => Some(InventoryModOperation::Consume),
            "inventory.configure" => Some(InventoryModOperation::Configure),
            "inventory.adjust-source-counter" => Some(InventoryModOperation::AdjustSourceCounter),
            _ => None,
        }
    }
}

/// The five actor mod operations (`ActorCallbackTable.operations`).
#[derive(Clone, Debug, PartialEq)]
pub struct ActorModOperations<Think, Touch, Use, Pain, Die> {
    pub think: Think,
    pub touch: Touch,
    pub use_: Use,
    pub pain: Pain,
    pub die: Die,
}

impl<Think, Touch, Use, Pain, Die> ActorModOperations<Think, Touch, Use, Pain, Die> {
    pub fn new(think: Think, touch: Touch, use_: Use, pain: Pain, die: Die) -> Self {
        Self {
            think,
            touch,
            use_,
            pain,
            die,
        }
    }
}

/// The four shared inventory mod operations
/// (`SharedInventoryTable.operations`).
#[derive(Clone, Debug, PartialEq)]
pub struct InventoryModOperations<Give, Consume, Configure, AdjustSourceCounter> {
    pub give: Give,
    pub consume: Consume,
    pub configure: Configure,
    pub adjust_source_counter: AdjustSourceCounter,
}

impl<Give, Consume, Configure, AdjustSourceCounter>
    InventoryModOperations<Give, Consume, Configure, AdjustSourceCounter>
{
    pub fn new(
        give: Give,
        consume: Consume,
        configure: Configure,
        adjust_source_counter: AdjustSourceCounter,
    ) -> Self {
        Self {
            give,
            consume,
            configure,
            adjust_source_counter,
        }
    }
}

/// The combat damage operation name (`damageOperation` on
/// `GameplayAuthority` in `src/world/gameplay/authority.ts`).
pub const DAMAGE_MOD_OPERATION: &str = "damage";

/// `ModOperations` in `src/world/session/mods.ts`: the shared
/// registration tables one session owner hands to every prepared
/// mod. The world layer instantiates with its actor operations,
/// `ModOperation<DamageRequest, DamageOutcome>` and inventory
/// operation table; contracts carries the bundle shape.
#[derive(Clone, Debug, PartialEq)]
pub struct ModOperations<Actors, Damage, Inventory> {
    pub actors: Actors,
    pub damage: Damage,
    pub inventory: Inventory,
}

impl<Actors, Damage, Inventory> ModOperations<Actors, Damage, Inventory> {
    pub fn new(actors: Actors, damage: Damage, inventory: Inventory) -> Self {
        Self {
            actors,
            damage,
            inventory,
        }
    }
}

/// Deferred unregistrations in reverse acquisition order,
/// mirroring `ResourceScope.defer`/`close` in
/// `src/world/session/resources.ts` as used by
/// `ModRegistrations.register` in `src/world/session/mods.ts`:
/// every successful registration defers its removal into the
/// owning scope, so closing the scope unregisters everything
/// the owner registered.
pub struct ModRegistrationScope {
    name: String,
    cleanups: Vec<Box<dyn FnMut() -> Result<(), String>>>,
    closed: bool,
}

impl ModRegistrationScope {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            cleanups: Vec::new(),
            closed: false,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.closed
    }

    pub fn assert_open(&self) -> Result<(), String> {
        if self.closed {
            return Err(format!("{} is closed", self.name));
        }
        Ok(())
    }

    pub fn defer(
        &mut self,
        cleanup: impl FnMut() -> Result<(), String> + 'static,
    ) -> Result<(), String> {
        self.assert_open()?;
        self.cleanups.push(Box::new(cleanup));
        Ok(())
    }

    /// Runs every deferred cleanup in reverse acquisition order,
    /// collecting failures (`AggregateError` in TS). Idempotent:
    /// a second close is a no-op.
    pub fn close(&mut self) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        self.closed = true;
        let mut errors: Vec<String> = Vec::new();
        while let Some(mut cleanup) = self.cleanups.pop() {
            if let Err(error) = cleanup() {
                errors.push(error);
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "Failed to close {}: {}",
                self.name,
                errors.join("; ")
            ))
        }
    }
}

/// Handle for one completed registration: which operation table
/// and under which owner stamp it was registered. The removal
/// itself is deferred into the owning [`ModRegistrationScope`];
/// TS `ModRegistrations.register` returns the remove closure and
/// defers the same closure into the per-mod `ResourceScope`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRegistrationToken {
    pub operation: String,
    pub identity: ModRegistrationIdentity,
}

/// Registration ordering token (`ModRegistrations` in
/// `src/world/session/mods.ts`): the owning instance provider and
/// its session-order index. Operation dispatch itself runs
/// through the operation tables in [`ModOperations`]; the
/// deferred unregistration runs through the owning scope.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModRegistrations {
    pub instance: ProviderId,
    pub order: i64,
}

impl ModRegistrations {
    /// `ModRegistrations.register(operation, contribution)` in
    /// `src/world/session/mods.ts`: asserts the per-mod scope
    /// open, stamps this instance's `provider` and `order` onto
    /// the contribution, runs the operation registration through
    /// `register_operation` (the world-owned `ModOperation`
    /// table, which faults on duplicate provider/id and
    /// conflicting replacements), defers the returned
    /// unregistration into the scope, and hands back the token.
    pub fn register(
        &self,
        scope: &mut ModRegistrationScope,
        operation: &str,
        contribution: &ModContribution,
        register_operation: impl FnOnce(
            ModRegistrationIdentity,
        )
            -> Result<Box<dyn FnMut() -> Result<(), String>>, String>,
    ) -> Result<ModRegistrationToken, String> {
        scope.assert_open()?;
        let identity = ModRegistrationIdentity {
            provider: self.instance.clone(),
            id: contribution.id.clone(),
            order: self.order,
        };
        let unregister = register_operation(identity.clone())?;
        scope.defer(unregister)?;
        Ok(ModRegistrationToken {
            operation: operation.to_string(),
            identity,
        })
    }
}

// ---------------------------------------------------------------------------
// Command invocation origin and seat unwrapping from
// `src/core/commands/index.ts` (`CommandInvocation`) and
// `src/console/commands.ts` (`seat` helper).
//
// Every console/seat command resolves its invoking seat by
// unwrapping `script` origins to the caller (`while
// (origin.kind === "script") origin = origin.caller`) and then
// taking the `local-seat` form. The core command-buffer
// `CommandInvocation` carries no source; this contracts record
// carries the `source` context (with its `origin`) on session
// rows so the unwrapping is expressible against contracts
// types. The contracts `CommandOrigin::Script` has no caller
// edge yet, so unwrapping stops at the first script layer and
// only a direct `local-seat` origin yields a seat; script-
// anchored seats appear once `common.rs` grows the caller chain.

/// `CommandInvocation` in `src/core/commands/index.ts` as a
/// contracts session row: the invoking source context plus the
/// parsed command text. The executable append/insert/execute
/// methods stay with the core command buffer.
#[derive(Clone, Debug)]
pub struct CommandInvocation {
    pub source: CommandContext,
    pub direct: bool,
    pub dialect: CommandDialect,
    pub argv: Vec<String>,
    pub args_text: String,
    pub raw: String,
}

impl CommandInvocation {
    /// `CommandInvocation.source.origin`.
    pub fn origin(&self) -> &CommandOrigin {
        &self.source.origin
    }

    /// `CommandInvocation.argv` without the command name
    /// (`CommandInvocation.args` in TS).
    pub fn args(&self) -> &[String] {
        if self.argv.is_empty() {
            &[]
        } else {
            &self.argv[1..]
        }
    }

    /// The command name (`argv[0]`), when present.
    pub fn command_name(&self) -> Option<&str> {
        self.argv.first().map(String::as_str)
    }

    /// The origin with script layers unwrapped to the caller
    /// (`while (origin.kind === "script") origin = origin.caller`).
    pub fn unwrapped_origin(&self) -> &CommandOrigin {
        unwrap_script_origin(&self.source.origin)
    }

    /// The invoking seat (`seat` helper in
    /// `src/console/commands.ts`): unwrap script origins, then
    /// take the `local-seat` form.
    pub fn seat(&self) -> Option<SeatId> {
        seat_from_origin(self.unwrapped_origin())
    }
}

/// Unwrap `script` origins to their caller (`while
/// (origin.kind === "script") origin = origin.caller`), the
/// resolution both input-command handlers in `src/input/seat.ts`
/// apply to `invocation.source.origin`. The contracts
/// `CommandOrigin::Script` carries no caller edge yet, so the
/// walk stops at the first script layer; once `common.rs` grows
/// `Script { name, caller }` (`contracts/common.ts`), follow
/// `caller` in the loop body.
pub fn unwrap_script_origin(origin: &CommandOrigin) -> &CommandOrigin {
    let mut current = origin;
    while let CommandOrigin::Script { caller, .. } = current {
        current = caller;
    }
    current
}

/// The invoking seat (`seat` helper in `src/console/commands.ts`,
/// applied by both input-command handlers in
/// `src/input/seat.ts`): unwrap script origins to the caller,
/// then take the `local-seat` form (see
/// [`unwrap_script_origin`]). Only an origin that unwraps to
/// `local-seat` yields a seat.
pub fn seat_from_origin(origin: &CommandOrigin) -> Option<SeatId> {
    match unwrap_script_origin(origin) {
        CommandOrigin::LocalSeat { seat, .. } => Some(seat.clone()),
        _ => None,
    }
}
